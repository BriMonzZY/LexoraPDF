//! Local reading history. The SQLite connection stays on the storage thread.
use anyhow::{Context, Result, ensure};
use reader_app::history::{Command, Entry, HistoryStore, Recorded};
use reader_app::settings::{
    DEFAULT_FONT_SIZE, DEFAULT_PROMPT, Profile, StoredProfile, valid_font_size,
};
use reader_core::{ReadingProgress, Rotation, Zoom};
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

const HISTORY_DB: &str = "history.sqlite3";

pub struct Store(Connection);

pub fn open() -> Result<Store> {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .context("找不到本地应用数据目录")?;
    open_in(&base)
}

fn open_in(base: &Path) -> Result<Store> {
    let dir = base.join("LexoraPDF");
    fs::create_dir_all(&dir)?;
    let path = dir.join(HISTORY_DB);
    if !path.try_exists()? {
        let legacy = base.join("PDFReader").join(HISTORY_DB);
        if legacy.try_exists()? {
            // Ask SQLite for a consistent snapshot, including any committed WAL pages.
            // Publish it only once, even if two windows start at the same time.
            let source = Connection::open_with_flags(legacy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let snapshot = tempfile::NamedTempFile::new_in(&dir)?.into_temp_path();
            source.execute(
                "VACUUM INTO ?1",
                [snapshot.to_str().context("历史数据库路径无法编码")?],
            )?;
            if let Err(err) = snapshot.persist_noclobber(&path)
                && err.error.kind() != ErrorKind::AlreadyExists
            {
                return Err(err.error.into());
            }
        }
    }
    Store::init(Connection::open(path)?)
}

impl Store {
    fn init(mut db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(3))?;
        db.pragma_update(None, "secure_delete", true)?;
        // Serialize the version check with the migration on concurrent startup.
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(version <= 5, "历史数据库版本过高");
        if version == 0 {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS recent_files (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     path TEXT NOT NULL COLLATE NOCASE UNIQUE,
                     opened_at INTEGER NOT NULL
                 );",
            )?;
        }
        if version < 2 {
            tx.execute_batch(
                "ALTER TABLE recent_files ADD COLUMN doc_hash BLOB;
                 CREATE INDEX recent_hash ON recent_files(doc_hash);
                 CREATE TABLE documents (
                     doc_hash BLOB NOT NULL PRIMARY KEY,
                     page_count INTEGER NOT NULL,
                     page INTEGER NOT NULL,
                     center_x REAL NOT NULL,
                     top_offset REAL NOT NULL,
                     zoom REAL,
                     rotations BLOB NOT NULL
                 ) STRICT;
                 PRAGMA user_version = 2;",
            )?;
        }
        if version < 3 {
            tx.execute_batch(
                "CREATE TABLE profiles (
                    profile_id INTEGER PRIMARY KEY CHECK (profile_id = 1),
                    base_url TEXT NOT NULL,
                    model TEXT NOT NULL,
                    source TEXT NOT NULL,
                    target TEXT NOT NULL,
                    credential_ref TEXT
                 ) STRICT;
                 PRAGMA user_version = 3;",
            )?;
        }
        if version < 4 {
            tx.execute_batch(
                "ALTER TABLE profiles ADD COLUMN prompt TEXT;
                 PRAGMA user_version = 4;",
            )?;
        }
        if version < 5 {
            tx.execute_batch(
                "ALTER TABLE profiles ADD COLUMN font_size INTEGER;
                 PRAGMA user_version = 5;",
            )?;
        }
        tx.commit()?;
        Ok(Self(db))
    }

    fn forget_unreferenced(db: &Connection) -> Result<()> {
        db.execute(
            "DELETE FROM documents WHERE NOT EXISTS (
             SELECT 1 FROM recent_files WHERE recent_files.doc_hash = documents.doc_hash
         )",
            [],
        )?;
        Ok(())
    }

    fn load(db: &Connection, hash: &[u8; 32], pages: usize) -> Result<Option<ReadingProgress>> {
        let progress = db
            .query_row(
                "SELECT page, center_x, top_offset, zoom, rotations FROM documents
             WHERE doc_hash = ?1 AND page_count = ?2 AND length(rotations) = ?2
               AND page >= 0 AND page < page_count",
                params![hash, pages as i64],
                |row| {
                    let page = row.get::<_, i64>(0)? as usize;
                    let center_x = row.get(1)?;
                    let top = row.get(2)?;
                    let zoom = row
                        .get::<_, Option<f64>>(3)?
                        .map_or(Zoom::Width, Zoom::Scale);
                    let turns: Vec<u8> = row.get(4)?;
                    let rotations: Option<Vec<_>> =
                        turns.into_iter().map(Rotation::from_quarters).collect();
                    Ok(rotations.map(|rotations| ReadingProgress {
                        page,
                        center_x,
                        top,
                        zoom,
                        rotations: rotations.into(),
                    }))
                },
            )
            .optional()?
            .flatten();
        Ok(progress.filter(|p| p.valid_for(pages)))
    }
}

impl HistoryStore for Store {
    fn profile(&mut self) -> Result<Option<StoredProfile>> {
        Ok(self
            .0
            .query_row(
                "SELECT base_url, model, source, target, credential_ref, COALESCE(prompt, ?1),
                        COALESCE(font_size, ?2)
             FROM profiles WHERE profile_id = 1",
                params![DEFAULT_PROMPT, i64::from(DEFAULT_FONT_SIZE)],
                |r| {
                    let font_size = u16::try_from(r.get::<_, i64>(6)?)
                        .ok()
                        .and_then(valid_font_size)
                        .unwrap_or(DEFAULT_FONT_SIZE);
                    Ok(StoredProfile {
                        profile: Profile {
                            base_url: r.get(0)?,
                            model: r.get(1)?,
                            source: r.get(2)?,
                            target: r.get(3)?,
                            prompt: r.get(5)?,
                        },
                        font_size,
                        credential: r.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    fn replace_profile(&mut self, stored: &StoredProfile) -> Result<Option<String>> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let old = tx
            .query_row(
                "SELECT credential_ref FROM profiles WHERE profile_id = 1",
                [],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        let p = &stored.profile;
        tx.execute(
            "INSERT OR REPLACE INTO profiles
                (profile_id,base_url,model,source,target,credential_ref,prompt,font_size)
             VALUES(1,?1,?2,?3,?4,?5,?6,?7)",
            params![
                p.base_url,
                p.model,
                p.source,
                p.target,
                stored.credential,
                p.prompt,
                i64::from(stored.font_size)
            ],
        )?;
        tx.commit()?;
        Ok(old)
    }

    fn record(&mut self, path: PathBuf, hash: Option<[u8; 32]>, pages: usize) -> Result<Recorded> {
        let path = std::path::absolute(path)?;
        let tx = self.0.transaction()?;
        // A new id protects a reopened file from stale deletes and saves.
        tx.execute(
            "INSERT OR REPLACE INTO recent_files (path, opened_at, doc_hash)
             VALUES (?1, unixepoch(), ?2)",
            params![path.to_str().context("文件路径无法编码")?, hash],
        )?;
        let id = tx.last_insert_rowid();
        Self::forget_unreferenced(&tx)?;
        let progress = match hash {
            Some(hash) => Self::load(&tx, &hash, pages)?,
            None => None,
        };
        tx.commit()?;
        Ok(Recorded { id, progress })
    }

    fn save(&mut self, id: i64, progress: ReadingProgress) -> Result<()> {
        let count = progress.rotations.len();
        ensure!(progress.valid_for(count), "阅读进度无效");
        // NULL zoom means fit to the current window. One byte per page
        // stores only user turns, never the /Rotate embedded in the PDF.
        let zoom = match progress.zoom {
            Zoom::Width => None,
            Zoom::Scale(factor) => Some(factor),
        };
        let turns: Vec<_> = progress.rotations.iter().map(|&r| r as u8).collect();
        // A deleted record must not be recreated by autosave or window close.
        self.0.execute(
            "INSERT OR REPLACE INTO documents
             (doc_hash, page_count, page, center_x, top_offset, zoom, rotations)
             SELECT doc_hash, ?2, ?3, ?4, ?5, ?6, ?7 FROM recent_files
             WHERE id = ?1 AND doc_hash IS NOT NULL",
            params![
                id,
                count as i64,
                progress.page as i64,
                progress.center_x,
                progress.top,
                zoom,
                turns
            ],
        )?;
        Ok(())
    }

    fn execute(&mut self, command: Command) -> Result<Vec<Entry>> {
        let removal = match command {
            Command::Remove(id) => Some(("DELETE FROM recent_files WHERE id = ?1", id)),
            Command::ClearThrough(id) => Some(("DELETE FROM recent_files WHERE id <= ?1", id)),
            Command::List => None,
        };
        if let Some((sql, id)) = removal {
            let tx = self.0.transaction()?;
            tx.execute(sql, [id])?;
            Self::forget_unreferenced(&tx)?;
            tx.commit()?;
        }
        let mut stmt = self.0.prepare(
            "SELECT id, path, strftime('%Y-%m-%d %H:%M', opened_at, 'unixepoch', 'localtime'),
                    page, page_count
             FROM recent_files LEFT JOIN documents USING (doc_hash)
             ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Entry {
                id: row.get(0)?,
                path: PathBuf::from(row.get::<_, String>(1)?),
                opened_at: row.get(2)?,
                progress: row
                    .get::<_, Option<i64>>(3)?
                    .zip(row.get::<_, Option<i64>>(4)?)
                    .filter(|&(page, count)| (0..count).contains(&page))
                    .map(|(page, count)| (page as usize, count as usize)),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reader_app::history::History;

    fn position(zoom: Zoom) -> ReadingProgress {
        ReadingProgress {
            page: 2,
            center_x: 0.65,
            top: 0.283,
            zoom,
            rotations: [Rotation::R90, Rotation::R0, Rotation::R270, Rotation::R180].into(),
        }
    }

    #[test]
    fn v3_upgrade_supplies_default_prompt_and_preserves_profile() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE profiles (
                profile_id INTEGER PRIMARY KEY, base_url TEXT NOT NULL, model TEXT NOT NULL,
                source TEXT NOT NULL, target TEXT NOT NULL, credential_ref TEXT
             ) STRICT;
             INSERT INTO profiles VALUES(1,'https://example.org/v1','custom','en','ja','opaque');
             PRAGMA user_version = 3;",
        )?;
        let mut store = Store::init(db)?;
        let mut stored = store.profile()?.unwrap();
        assert_eq!(stored.profile.base_url, "https://example.org/v1");
        assert_eq!(stored.profile.model, "custom");
        assert_eq!(stored.profile.source, "en");
        assert_eq!(stored.profile.target, "ja");
        assert_eq!(stored.credential.as_deref(), Some("opaque"));
        assert_eq!(stored.profile.prompt, DEFAULT_PROMPT);
        assert_eq!(stored.font_size, DEFAULT_FONT_SIZE);
        stored.profile.prompt = "用{目标语言}翻译。\n保留编号和单位。".into();
        stored.font_size = 20;
        store.replace_profile(&stored)?;
        let saved = Store::init(store.0)?.profile()?.unwrap();
        assert!(saved.profile == stored.profile);
        assert_eq!(saved.font_size, 20);
        assert_eq!(saved.credential, stored.credential);
        Ok(())
    }

    #[test]
    fn v4_upgrade_supplies_default_font_size_and_clamps_invalid_values() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE profiles (
                profile_id INTEGER PRIMARY KEY, base_url TEXT NOT NULL, model TEXT NOT NULL,
                source TEXT NOT NULL, target TEXT NOT NULL, credential_ref TEXT, prompt TEXT
             ) STRICT;
             INSERT INTO profiles VALUES(1,'https://example.org/v1','custom','en','ja','opaque','保留术语');
             PRAGMA user_version = 4;",
        )?;
        let mut store = Store::init(db)?;
        let stored = store.profile()?.unwrap();
        assert_eq!(stored.profile.prompt, "保留术语");
        assert_eq!(stored.font_size, DEFAULT_FONT_SIZE);
        assert_eq!(stored.credential.as_deref(), Some("opaque"));
        for bad in [-5_i64, 0, 11, 33, 999] {
            store
                .0
                .execute("UPDATE profiles SET font_size = ?1", [bad])?;
            assert_eq!(store.profile()?.unwrap().font_size, DEFAULT_FONT_SIZE);
        }
        Ok(())
    }

    #[test]
    fn profile_survives_history_clear_and_can_forget_its_reference() -> Result<()> {
        let mut storage = Store::init(Connection::open_in_memory()?)?;
        assert!(storage.profile()?.is_none());
        let mut settings = StoredProfile {
            profile: Profile::default(),
            font_size: 22,
            credential: Some("opaque".into()),
        };
        assert_eq!(storage.replace_profile(&settings)?, None);
        storage.execute(Command::ClearThrough(99))?;
        let loaded = storage.profile()?.unwrap();
        assert!(loaded.profile == settings.profile);
        assert_eq!(loaded.font_size, 22);
        settings.credential = None;
        assert_eq!(
            storage.replace_profile(&settings)?.as_deref(),
            Some("opaque")
        );
        let forgotten = storage.profile()?.unwrap();
        assert!(forgotten.credential.is_none());
        assert_eq!(forgotten.font_size, 22);
        Ok(())
    }

    #[test]
    fn imports_legacy_progress_once_without_changing_the_original() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let old = tmp.path().join("PDFReader");
        fs::create_dir(&old)?;
        let mut legacy = Store::init(Connection::open(old.join(HISTORY_DB))?)?;
        legacy.0.pragma_update(None, "journal_mode", "WAL")?;
        let hash = [5; 32];
        let id = legacy.record("示例.pdf".into(), Some(hash), 4)?.id;
        let p = position(Zoom::Scale(1.44));
        legacy.save(id, p.clone())?;

        let mut migrated = open_in(tmp.path())?;
        assert!(tmp.path().join("LexoraPDF").join(HISTORY_DB).is_file());
        assert_eq!(migrated.execute(Command::List)?[0].id, id);
        assert_eq!(Store::load(&migrated.0, &hash, 4)?, Some(p.clone()));
        migrated.execute(Command::Remove(id))?;
        drop(migrated);
        assert!(open_in(tmp.path())?.execute(Command::List)?.is_empty());
        assert_eq!(Store::load(&legacy.0, &hash, 4)?, Some(p));
        Ok(())
    }

    #[test]
    fn failed_import_allows_retry() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let old = tmp.path().join("PDFReader");
        fs::create_dir(&old)?;
        fs::write(old.join(HISTORY_DB), b"not a database")?;
        assert!(open_in(tmp.path()).is_err());
        assert!(!tmp.path().join("LexoraPDF").join(HISTORY_DB).exists());
        Ok(())
    }

    #[test]
    fn v1_migration_preserves_history_and_progress_survives_restart() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("history.sqlite3");
        let db = Connection::open(&path)?;
        db.execute_batch(
            "CREATE TABLE recent_files (
            id INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL COLLATE NOCASE UNIQUE,
            opened_at INTEGER NOT NULL);
            INSERT INTO recent_files (path, opened_at) VALUES ('old.pdf', unixepoch());
            PRAGMA user_version = 1;",
        )?;
        let mut store = Store::init(db)?;
        assert_eq!(
            store.execute(Command::List)?[0].path,
            PathBuf::from("old.pdf")
        );
        let hash = Some([7; 32]);
        let a = store.record("甲.pdf".into(), hash, 4)?;
        assert!(a.progress.is_none());
        store.save(a.id, position(Zoom::Scale(1.44)))?;
        drop(store);
        let mut store = Store::init(Connection::open(&path)?)?;
        let b = store.record("乙.pdf".into(), hash, 4)?;
        assert_eq!(b.progress, Some(position(Zoom::Scale(1.44))));
        assert_eq!(store.execute(Command::List)?[0].progress, Some((2, 4)));
        store.save(b.id, position(Zoom::Width))?;
        assert!(
            store
                .record("乙.pdf".into(), Some([1; 32]), 4)?
                .progress
                .is_none()
        );
        assert_eq!(
            store.record("甲.pdf".into(), hash, 4)?.progress,
            Some(position(Zoom::Width))
        );
        Ok(())
    }

    #[test]
    fn stale_writes_cannot_restore_forgotten_progress() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let hash = [4; 32];
        let a = store.record("a.pdf".into(), Some(hash), 4)?;
        let b = store.record("b.pdf".into(), Some(hash), 4)?;
        store.save(a.id, position(Zoom::Width))?;
        store.execute(Command::Remove(a.id))?;
        store.save(a.id, position(Zoom::Scale(2.)))?;
        assert_eq!(
            Store::load(&store.0, &hash, 4)?,
            Some(position(Zoom::Width))
        );
        store.execute(Command::ClearThrough(b.id))?;
        store.save(b.id, position(Zoom::Width))?;
        assert!(
            store
                .record("b.pdf".into(), Some(hash), 4)?
                .progress
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn invalid_or_mismatched_rows_do_not_block_opening() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let hash = [9; 32];
        let a = store.record("a.pdf".into(), Some(hash), 4)?;
        store.save(a.id, position(Zoom::Width))?;
        assert!(Store::load(&store.0, &hash, 5)?.is_none());
        for sql in [
            "UPDATE documents SET page = -1",
            "UPDATE documents SET zoom = 0",
            "UPDATE documents SET rotations = X'00030902'",
            "UPDATE documents SET rotations = X'01'",
        ] {
            store.save(a.id, position(Zoom::Width))?;
            store.0.execute(sql, [])?;
            assert!(Store::load(&store.0, &hash, 4)?.is_none());
        }
        Ok(())
    }

    #[test]
    fn recent_order_dedup_and_single_deletion_use_the_full_path() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let a = std::path::absolute("第一章/笔记.pdf")?;
        let b = std::path::absolute("第二章/笔记.pdf")?;
        let first = store.record(a.clone(), Some([1; 32]), 4)?.id;
        store.record(b.clone(), Some([2; 32]), 4)?;
        store.record(a.clone(), Some([1; 32]), 4)?;
        let rows = store.execute(Command::List)?;
        assert_eq!(rows.len(), 2);
        assert_eq!((&rows[0].path, &rows[1].path), (&a, &b));
        assert_eq!(rows[0].opened_at.len(), 16);
        assert_eq!(store.execute(Command::Remove(first))?.len(), 2);
        let rest = store.execute(Command::Remove(rows[0].id))?;
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].path, b);
        Ok(())
    }

    #[test]
    fn shutdown_drains_writes_and_clear_preserves_later_opens() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("history.sqlite3");
        let db = path.clone();
        let (history, thread) = History::start(move || Store::init(Connection::open(&db)?));
        drop(history.record("文档.pdf".into(), Some([1; 32]), 4));
        drop(history.record("sample.pdf".into(), Some([2; 32]), 4));
        drop(history);
        thread.join().unwrap();
        let mut store = Store::init(Connection::open(path)?)?;
        let rows = store.execute(Command::List)?;
        assert_eq!(rows.len(), 2);
        store.record("文档.pdf".into(), Some([1; 32]), 4)?;
        let rest = store.execute(Command::ClearThrough(rows[0].id))?;
        assert_eq!(rest.len(), 1);
        assert!(store.execute(Command::ClearThrough(rest[0].id))?.is_empty());
        Ok(())
    }
}
