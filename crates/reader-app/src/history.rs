//! Unlike viewport requests, history writes must never be coalesced.
use anyhow::{Context, Result};
use std::{path::PathBuf, sync::mpsc, thread};
use tokio::sync::oneshot;

#[derive(Debug)]
pub struct Entry {
    pub id: i64,
    pub path: PathBuf,
    pub opened_at: String,
}

pub enum Command {
    Record(PathBuf),
    List,
    Remove(i64),
    /// Only remove entries the user could see at confirmation time.
    ClearThrough(i64),
}

pub trait HistoryStore {
    fn execute(&mut self, command: Command) -> Result<Vec<Entry>>;
}

type Request = (Command, oneshot::Sender<Result<Vec<Entry>>>);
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
                for (command, reply) in rx {
                    let result = (|| {
                        let db = match &mut store {
                            Some(db) => db,
                            None => store.insert(connect()?),
                        };
                        db.execute(command)
                    })();
                    // Finish queued writes even after the window has closed.
                    let _ = reply.send(result);
                }
            })
            .expect("start history store");
        (Self(tx), thread)
    }

    /// Enqueue immediately, before returning the asynchronous reply.
    pub fn request(&self, command: Command) -> impl Future<Output = Result<Vec<Entry>>> + 'static {
        let (tx, rx) = oneshot::channel();
        let _ = self.0.send((command, tx));
        async move { rx.await.context("历史记录服务已停止")? }
    }
}
