//! Local reading history. The SQLite connection stays on the storage thread.
use anyhow::{Context, Result, ensure};
use reader_app::history::{Command, Entry, HistoryStore};
use rusqlite::Connection;
use std::{env, fs, path::PathBuf, time::Duration};

pub struct Store(Connection);

pub fn open() -> Result<Store> {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .context("找不到本地应用数据目录")?;
    let dir = base.join("PDFReader");
    fs::create_dir_all(&dir)?;
    Store::init(Connection::open(dir.join("history.sqlite3"))?)
}

impl Store {
    fn init(db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(3))?;
        db.pragma_update(None, "secure_delete", true)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(version <= 1, "历史数据库版本过高");
        if version == 0 {
            db.execute_batch(
                "BEGIN IMMEDIATE;
                 CREATE TABLE IF NOT EXISTS recent_files (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     path TEXT NOT NULL COLLATE NOCASE UNIQUE,
                     opened_at INTEGER NOT NULL
                 );
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        Ok(Self(db))
    }
}

impl HistoryStore for Store {
    fn execute(&mut self, command: Command) -> Result<Vec<Entry>> {
        match command {
            Command::Record(path) => {
                let path = std::path::absolute(path)?;
                // A new id orders opens within the same second and protects
                // a reopened file from a stale delete in a different window.
                self.0.execute(
                    "INSERT OR REPLACE INTO recent_files (path, opened_at) VALUES (?1, unixepoch())",
                    [path.to_str().context("文件路径无法编码")?],
                )?;
            }
            Command::Remove(id) => {
                self.0
                    .execute("DELETE FROM recent_files WHERE id = ?1", [id])?;
            }
            Command::ClearThrough(id) => {
                self.0
                    .execute("DELETE FROM recent_files WHERE id <= ?1", [id])?;
            }
            Command::List => {}
        }
        let mut stmt = self.0.prepare(
            "SELECT id, path, strftime('%Y-%m-%d %H:%M', opened_at, 'unixepoch', 'localtime')
             FROM recent_files ORDER BY id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Entry {
                id: row.get(0)?,
                path: PathBuf::from(row.get::<_, String>(1)?),
                opened_at: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reader_app::history::History;

    #[test]
    fn recent_order_dedup_and_single_deletion_use_the_full_path() -> Result<()> {
        let mut store = Store::init(Connection::open_in_memory()?)?;
        let a = std::path::absolute("第一章/笔记.pdf")?;
        let b = std::path::absolute("第二章/笔记.pdf")?;
        let first = store.execute(Command::Record(a.clone()))?[0].id;
        store.execute(Command::Record(b.clone()))?;
        let rows = store.execute(Command::Record(a.clone()))?;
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
        drop(history.request(Command::Record("文档.pdf".into())));
        drop(history.request(Command::Record("sample.pdf".into())));
        drop(history);
        thread.join().unwrap();
        let mut store = Store::init(Connection::open(path)?)?;
        let rows = store.execute(Command::List)?;
        assert_eq!(rows.len(), 2);
        store.execute(Command::Record("文档.pdf".into()))?;
        let rest = store.execute(Command::ClearThrough(rows[0].id))?;
        assert_eq!(rest.len(), 1);
        assert!(store.execute(Command::ClearThrough(rest[0].id))?.is_empty());
        Ok(())
    }
}
