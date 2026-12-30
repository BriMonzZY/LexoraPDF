//! Local reading history. The SQLite connection stays on the storage thread.
use anyhow::{Context, Result, ensure};
use reader_app::history::{Command, Entry, Fingerprint, HashFile, HistoryStore, Recorded};
use reader_app::settings::{
    DEFAULT_FONT_SIZE, DEFAULT_PROMPT, Profile, StoredProfile, ThemePreference, valid_font_size,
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
// NULL already means fit width. Reserve a value outside the valid scale range.
const FIT_HEIGHT: f64 = -1.;
// The uninstaller leaves this empty marker only when a legacy database exists.
const SKIP_LEGACY_IMPORT: &str = ".skip-legacy-import";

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
    let marker = dir.join(SKIP_LEGACY_IMPORT);
    let new_database = !path.try_exists()?;
    let skip_import = new_database && marker.try_exists()?;
    if new_database && !skip_import {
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
    let store = Store::init(Connection::open(path)?)?;
    // Once a new database exists it prevents further imports on its own.
    if skip_import {
        let _ = fs::remove_file(marker);
    }
    Ok(store)
}

impl Store {
    fn init(mut db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(3))?;
        db.pragma_update(None, "secure_delete", true)?;
        // Serialize the version check with the migration on concurrent startup.
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(version <= 6, "历史数据库版本过高");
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
        if version < 6 {
            tx.execute_batch(
                "ALTER TABLE recent_files ADD COLUMN file_version BLOB;
                 ALTER TABLE recent_files ADD COLUMN probe BLOB;
                 PRAGMA user_version = 6;",
            )?;
        }
        // Independent preferences are additive. Older readers can still open the v6 history.
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS preferences (
                name TEXT PRIMARY KEY,
                value TEXT NOT NULL
             ) STRICT;",
        )?;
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

    fn cached_hash(&self, path: &str, version: &[u8; 32]) -> Result<Option<[u8; 32]>> {
        Ok(self
            .0
            .query_row(
                "SELECT doc_hash FROM recent_files
             WHERE path = ?1 AND file_version = ?2 AND length(doc_hash) = 32",
                params![path, version],
                |row| row.get(0),
            )
            .optional()?)
    }

    fn may_have_progress(&self, pages: usize, probe: &[u8; 32]) -> Result<bool> {
        // Old rows have no probe. They must still be checked by full hash.
        Ok(self.0.query_row(
            "SELECT EXISTS (
                 SELECT 1 FROM documents JOIN recent_files USING (doc_hash)
                 WHERE page_count = ?1 AND (probe IS NULL OR probe = ?2)
             )",
            params![pages as i64, probe],
            |row| row.get(0),
        )?)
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
                    let zoom = match row.get::<_, Option<f64>>(3)? {
                        None => Zoom::Width,
                        Some(FIT_HEIGHT) => Zoom::Height,
                        Some(factor) => Zoom::Scale(factor),
                    };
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
    fn theme(&mut self) -> Result<ThemePreference> {
        let value: Option<String> = self
            .0
            .query_row(
                "SELECT value FROM preferences WHERE name = 'theme'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(match value.as_deref() {
            Some("light") => ThemePreference::Light,
            Some("dark") => ThemePreference::Dark,
            _ => ThemePreference::System,
        })
    }

    fn save_theme(&mut self, theme: ThemePreference) -> Result<()> {
        let value = match theme {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
        };
        self.0.execute(
            "INSERT OR REPLACE INTO preferences (name, value) VALUES ('theme', ?1)",
            [value],
        )?;
        Ok(())
    }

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

    fn record(
        &mut self,
        path: PathBuf,
        fingerprint: Option<Fingerprint>,
        pages: usize,
    ) -> Result<Recorded> {
        let path = std::path::absolute(path)?;
        let path = path.to_str().context("文件路径无法编码")?;
        let mut file_version = None;
        let mut probe = None;
        let mut pending_hash = None;
        // Never hold a SQLite transaction across a file scan. Only a verified
        // full hash may restore progress, including for copies and v5 records.
        let hash = match fingerprint {
            None => None,
            Some(Fingerprint::Known(hash)) => Some(hash),
            Some(Fingerprint::Large {
                version,
                probe: sample,
                hash_file,
            }) => {
                file_version = Some(version);
                probe = Some(sample);
                if let Some(hash) = self.cached_hash(path, &version)? {
                    Some(hash)
                } else if self.may_have_progress(pages, &sample)? {
                    Some(hash_file()?)
                } else {
                    // No position to restore. Reading without moving never
                    // needs a full scan. The first save will attach the hash.
                    pending_hash = Some(hash_file);
                    None
                }
            }
        };
        let tx = self.0.transaction()?;
        // A new id protects a reopened file from stale deletes and saves.
        tx.execute(
            "INSERT OR REPLACE INTO recent_files (path, opened_at, doc_hash, file_version, probe)
             VALUES (?1, unixepoch(), ?2, ?3, ?4)",
            params![path, hash, file_version, probe],
        )?;
        let id = tx.last_insert_rowid();
        Self::forget_unreferenced(&tx)?;
        let progress = match hash {
            Some(hash) => Self::load(&tx, &hash, pages)?,
            None => None,
        };
        tx.commit()?;
        Ok(Recorded {
            id,
            progress,
            pending_hash,
        })
    }

    fn save(
        &mut self,
        id: i64,
        progress: ReadingProgress,
        pending_hash: Option<HashFile>,
    ) -> Result<()> {
        let count = progress.rotations.len();
        ensure!(progress.valid_for(count), "阅读进度无效");
        // Closing can enqueue another save while the first is still in flight.
        // Check its id first, then guard the update again after the slow read.
        let new_hash = if let Some(hash_file) = pending_hash
            && self.0.query_row(
                "SELECT EXISTS (SELECT 1 FROM recent_files WHERE id = ?1 AND doc_hash IS NULL)",
                [id],
                |row| row.get::<_, bool>(0),
            )? {
            Some(hash_file()?)
        } else {
            None
        };
        let zoom = match progress.zoom {
            Zoom::Width => None,
            Zoom::Height => Some(FIT_HEIGHT),
            Zoom::Scale(factor) => Some(factor),
        };
        // One byte per page stores only user turns, never the /Rotate embedded in the PDF.
        let turns: Vec<_> = progress.rotations.iter().map(|&r| r as u8).collect();
        // Publish the digest and its first position together.
        let tx = self.0.transaction()?;
        if let Some(hash) = new_hash {
            tx.execute(
                "UPDATE recent_files SET doc_hash = ?2 WHERE id = ?1 AND doc_hash IS NULL",
                params![id, hash],
            )?;
        }
        // A deleted record must not be recreated by autosave or window close.
        tx.execute(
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
        tx.commit()?;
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
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::Relaxed},
    };

    fn known(hash: [u8; 32]) -> Option<Fingerprint> {
        Some(Fingerprint::Known(hash))
    }

    fn position(zoom: Zoom) -> ReadingProgress {
        ReadingProgress {
            page: 2,
            center_x: 0.65,
            top: 0.283,
            zoom,
            rotations: [Rotation::R90, Rotation::R0, Rotation::R270, Rotation::R180].into(),
        }
    }

    fn large(version: u8, probe: u8, digest: u8, scans: &Arc<AtomicUsize>) -> Option<Fingerprint> {
        let scans = scans.clone();
        Some(Fingerprint::Large {
            version: [version; 32],
            probe: [probe; 32],
            hash_file: Arc::new(move || {
                scans.fetch_add(1, Relaxed);
                Ok([digest; 32])
            }),
        })
    }

    #[test]
    fn large_files_skip_scans_on_open_and_reuse_only_verified_versions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = dir.path().join(HISTORY_DB);
        let mut store = Store::init(Connection::open(&db)?)?;
        let scans = Arc::new(AtomicUsize::new(0));
        let first = store.record("a.pdf".into(), large(1, 7, 8, &scans), 4)?;
        assert_eq!(scans.load(Relaxed), 0);
        assert!(first.progress.is_none() && first.pending_hash.is_some());
        let saved = position(Zoom::Width);
        store.save(
            first.id,
            position(Zoom::Scale(2.)),
            first.pending_hash.clone(),
        )?;
        store.save(first.id, saved.clone(), first.pending_hash)?;
        assert_eq!(scans.load(Relaxed), 1);
        assert_eq!(Store::load(&store.0, &[8; 32], 4)?, Some(saved.clone()));
        drop(store);

        let mut store = Store::init(Connection::open(db)?)?;
        let same = store.record("a.pdf".into(), large(1, 7, 8, &scans), 4)?;
        assert_eq!(same.progress, Some(saved.clone()));
        assert!(same.pending_hash.is_none());
        assert_eq!(scans.load(Relaxed), 1);
        let copy = store.record("b.pdf".into(), large(2, 7, 8, &scans), 4)?;
        assert_eq!(copy.progress, Some(saved));
        assert_eq!(scans.load(Relaxed), 2);

        // Identical sampled bytes, different version and full content.
        let replaced = store.record("a.pdf".into(), large(3, 7, 9, &scans), 4)?;
        assert!(replaced.progress.is_none());
        assert_eq!(scans.load(Relaxed), 3);
        let unrelated = store.record("c.pdf".into(), large(4, 6, 5, &scans), 4)?;
        store.execute(Command::Remove(unrelated.id))?;
        store.save(unrelated.id, position(Zoom::Width), unrelated.pending_hash)?;
        assert_eq!(scans.load(Relaxed), 3);
        assert!(Store::load(&store.0, &[5; 32], 4)?.is_none());
        Ok(())
    }

    #[test]
    fn upgrade_verifies_old_hash_once_before_resuming() -> Result<()> {
        let mut old = Store::init(Connection::open_in_memory()?)?;
        let saved = position(Zoom::Scale(1.44));
        let id = old.record("legacy.pdf".into(), known([4; 32]), 4)?.id;
        old.save(id, saved.clone(), None)?;
        old.0.execute_batch(
            "ALTER TABLE recent_files DROP COLUMN file_version;
             ALTER TABLE recent_files DROP COLUMN probe;
             PRAGMA user_version = 5;",
        )?;
        let mut store = Store::init(old.0)?;
        let scans = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            let record = store.record("legacy.pdf".into(), large(1, 2, 4, &scans), 4)?;
            assert_eq!(record.progress.as_ref(), Some(&saved));
            assert_eq!(scans.load(Relaxed), 1);
        }
        Ok(())
    }

    #[test]
    fn failed_or_superseded_scan_cannot_bind_the_wrong_content() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let scans = Arc::new(AtomicUsize::new(0));
        let old = store.record("a.pdf".into(), large(1, 1, 1, &scans), 4)?;
        let now = store.record("a.pdf".into(), large(2, 2, 2, &scans), 4)?;
        let p = position(Zoom::Width);
        store.save(old.id, p.clone(), old.pending_hash)?;
        assert_eq!(scans.load(Relaxed), 0);
        let changed: HashFile = Arc::new(|| anyhow::bail!("changed"));
        assert!(store.save(now.id, p.clone(), Some(changed)).is_err());
        assert!(store.execute(Command::List)?[0].progress.is_none());
        store.save(now.id, p.clone(), now.pending_hash)?;
        assert_eq!(Store::load(&store.0, &[2; 32], 4)?, Some(p));
        Ok(())
    }

    #[test]
    fn v3_upgrade_supplies_default_prompt_and_preserves_profile() -> Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE recent_files (id INTEGER PRIMARY KEY);
             CREATE TABLE profiles (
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
            "CREATE TABLE recent_files (id INTEGER PRIMARY KEY);
             CREATE TABLE profiles (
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
    fn theme_survives_restart_and_history_clear_without_a_profile() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut store = open_in(tmp.path())?;
        assert_eq!(store.theme()?, ThemePreference::System);
        for theme in [
            ThemePreference::Dark,
            ThemePreference::Light,
            ThemePreference::System,
        ] {
            store.save_theme(theme)?;
            store.execute(Command::ClearThrough(i64::MAX))?;
            drop(store);
            store = open_in(tmp.path())?;
            assert_eq!(store.theme()?, theme);
            assert!(store.profile()?.is_none());
        }
        store
            .0
            .execute("UPDATE preferences SET value = 'unknown'", [])?;
        assert_eq!(store.theme()?, ThemePreference::System);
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
        let id = legacy.record("示例.pdf".into(), known(hash), 4)?.id;
        let p = position(Zoom::Scale(1.44));
        legacy.save(id, p.clone(), None)?;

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
    fn uninstall_cleanup_prevents_reimporting_legacy_history() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let old = tmp.path().join("PDFReader");
        fs::create_dir(&old)?;
        let mut legacy = Store::init(Connection::open(old.join(HISTORY_DB))?)?;
        legacy.record("旧文档.pdf".into(), known([5; 32]), 4)?;
        let dir = tmp.path().join("LexoraPDF");
        fs::create_dir(&dir)?;
        let marker = dir.join(SKIP_LEGACY_IMPORT);
        fs::write(&marker, [])?;

        assert!(open_in(tmp.path())?.execute(Command::List)?.is_empty());
        assert!(!marker.try_exists()?);
        assert!(open_in(tmp.path())?.execute(Command::List)?.is_empty());
        assert_eq!(legacy.execute(Command::List)?.len(), 1);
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
        let hash = [7; 32];
        let a = store.record("甲.pdf".into(), known(hash), 4)?;
        assert!(a.progress.is_none());
        store.save(a.id, position(Zoom::Scale(1.44)), None)?;
        drop(store);
        let mut store = Store::init(Connection::open(&path)?)?;
        let b = store.record("乙.pdf".into(), known(hash), 4)?;
        assert_eq!(b.progress, Some(position(Zoom::Scale(1.44))));
        assert_eq!(store.execute(Command::List)?[0].progress, Some((2, 4)));
        store.save(b.id, position(Zoom::Width), None)?;
        assert!(
            store
                .record("乙.pdf".into(), known([1; 32]), 4)?
                .progress
                .is_none()
        );
        assert_eq!(
            store.record("甲.pdf".into(), known(hash), 4)?.progress,
            Some(position(Zoom::Width))
        );
        Ok(())
    }

    #[test]
    fn fit_height_round_trips_alongside_width_and_fixed_zoom() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let hash = [5; 32];
        let doc = store.record("a.pdf".into(), known(hash), 4)?;
        for zoom in [Zoom::Height, Zoom::Width, Zoom::Scale(1.2)] {
            store.save(doc.id, position(zoom), None)?;
            assert_eq!(Store::load(&store.0, &hash, 4)?, Some(position(zoom)));
        }
        Ok(())
    }

    #[test]
    fn stale_writes_cannot_restore_forgotten_progress() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let hash = [4; 32];
        let a = store.record("a.pdf".into(), known(hash), 4)?;
        let b = store.record("b.pdf".into(), known(hash), 4)?;
        store.save(a.id, position(Zoom::Width), None)?;
        store.execute(Command::Remove(a.id))?;
        store.save(a.id, position(Zoom::Scale(2.)), None)?;
        assert_eq!(
            Store::load(&store.0, &hash, 4)?,
            Some(position(Zoom::Width))
        );
        store.execute(Command::ClearThrough(b.id))?;
        store.save(b.id, position(Zoom::Width), None)?;
        assert!(
            store
                .record("b.pdf".into(), known(hash), 4)?
                .progress
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn invalid_or_mismatched_rows_do_not_block_opening() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let hash = [9; 32];
        let a = store.record("a.pdf".into(), known(hash), 4)?;
        store.save(a.id, position(Zoom::Width), None)?;
        assert!(Store::load(&store.0, &hash, 5)?.is_none());
        for sql in [
            "UPDATE documents SET page = -1",
            "UPDATE documents SET zoom = 0",
            "UPDATE documents SET rotations = X'00030902'",
            "UPDATE documents SET rotations = X'01'",
        ] {
            store.save(a.id, position(Zoom::Width), None)?;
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
        let first = store.record(a.clone(), known([1; 32]), 4)?.id;
        store.record(b.clone(), known([2; 32]), 4)?;
        store.record(a.clone(), known([1; 32]), 4)?;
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
        drop(history.record("文档.pdf".into(), known([1; 32]), 4));
        drop(history.record("sample.pdf".into(), known([2; 32]), 4));
        drop(history);
        thread.join().unwrap();
        let mut store = Store::init(Connection::open(path)?)?;
        let rows = store.execute(Command::List)?;
        assert_eq!(rows.len(), 2);
        store.record("文档.pdf".into(), known([1; 32]), 4)?;
        let rest = store.execute(Command::ClearThrough(rows[0].id))?;
        assert_eq!(rest.len(), 1);
        assert!(store.execute(Command::ClearThrough(rest[0].id))?.is_empty());
        Ok(())
    }
}
