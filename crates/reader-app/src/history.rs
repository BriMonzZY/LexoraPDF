//! History and progress use the same FIFO. A reopen must see the preceding save.
use crate::settings::{StoredProfile, ThemePreference};
use anyhow::{Context, Result};
use reader_core::ReadingProgress;
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
};
use tokio::sync::oneshot;

#[derive(Debug)]
pub struct Entry {
    pub id: i64,
    pub path: PathBuf,
    pub opened_at: String,
    /// Zero-based page index and page count, when progress has been saved.
    pub progress: Option<(usize, usize)>,
}

pub enum Command {
    List,
    Remove(i64),
    /// Only remove entries the user could see at confirmation time.
    ClearThrough(i64),
}

/// Runs only on the history FIFO. A checkpoint and a final save can both
/// hold a reference until the first write has been acknowledged.
pub type HashFile = Arc<dyn Fn() -> Result<[u8; 32]> + Send + Sync>;

pub enum Fingerprint {
    Known([u8; 32]),
    Large {
        /// Identifies one version of one file on disk, including its probe.
        version: [u8; 32],
        /// Different probes rule out identical content. A match alone never proves it.
        probe: [u8; 32],
        hash_file: HashFile,
    },
}

pub struct Recorded {
    pub id: i64,
    pub progress: Option<ReadingProgress>,
    pub pending_hash: Option<HashFile>,
}

pub trait HistoryStore {
    fn theme(&mut self) -> Result<ThemePreference>;
    fn save_theme(&mut self, theme: ThemePreference) -> Result<()>;
    fn profile(&mut self) -> Result<Option<StoredProfile>>;
    /// Replace the one active profile and return the superseded credential reference.
    fn replace_profile(&mut self, profile: &StoredProfile) -> Result<Option<String>>;
    fn execute(&mut self, command: Command) -> Result<Vec<Entry>>;
    fn record(
        &mut self,
        path: PathBuf,
        fingerprint: Option<Fingerprint>,
        pages: usize,
    ) -> Result<Recorded>;
    fn save(
        &mut self,
        id: i64,
        progress: ReadingProgress,
        pending_hash: Option<HashFile>,
    ) -> Result<()>;
}

type Request = Box<dyn FnOnce(Result<&mut dyn HistoryStore>) + Send>;
#[derive(Clone)]
pub struct History(mpsc::Sender<Request>);

impl History {
    pub fn start<S: HistoryStore>(
        connect: impl Fn() -> Result<S> + Send + 'static,
    ) -> (Self, thread::JoinHandle<()>) {
        let (tx, rx) = mpsc::channel::<Request>();
        let thread = thread::Builder::new()
            .name("history".into())
            .spawn(move || {
                let mut store = None;
                for request in rx {
                    let db = match &mut store {
                        Some(db) => Ok(db),
                        None => connect().map(|db| store.insert(db)),
                    };
                    request(db.map(|db| db as &mut dyn HistoryStore));
                }
            })
            .expect("start history store");
        (Self(tx), thread)
    }

    /// Enqueue immediately, before returning the asynchronous reply.
    pub(crate) fn enqueue<T: Send + 'static, F>(
        &self,
        run: F,
    ) -> impl Future<Output = Result<T>> + use<T, F>
    where
        F: FnOnce(&mut dyn HistoryStore) -> Result<T> + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        let _ = self.0.send(Box::new(move |store| {
            // Finish queued writes even if the window has dropped the reply.
            let _ = tx.send(store.and_then(run));
        }));
        async move { rx.await.context("历史记录服务已停止")? }
    }

    pub fn request(&self, command: Command) -> impl Future<Output = Result<Vec<Entry>>> + 'static {
        self.enqueue(move |db| db.execute(command))
    }

    pub fn record(
        &self,
        path: PathBuf,
        fingerprint: Option<Fingerprint>,
        pages: usize,
    ) -> impl Future<Output = Result<Recorded>> + 'static {
        self.enqueue(move |db| db.record(path, fingerprint, pages))
    }

    pub fn save(
        &self,
        id: i64,
        progress: ReadingProgress,
        pending_hash: Option<HashFile>,
    ) -> impl Future<Output = Result<()>> + use<> {
        self.enqueue(move |db| db.save(id, progress, pending_hash))
    }
}
