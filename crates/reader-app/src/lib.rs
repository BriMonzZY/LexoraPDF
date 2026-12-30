//! A single foreground session. The watch slot coalesces wheel/selection bursts.
//! Only one unit of work can be in PDFium at any time.
pub mod history;
pub mod settings;
pub mod translation;

use anyhow::{Context, Result};
use reader_core::{
    Bookmark, Destination, MAX_PAGE_BYTES, PageBitmap, PageOffset, PageSize, RenderSpec, Rotation,
    SearchMatch, Selection, SelectionRequest,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};
use tokio::sync::{mpsc, oneshot, watch};

pub struct OpenFile {
    pub path: PathBuf,
    pub password: Option<String>,
}

pub struct Document {
    pub count: usize,
    pub first: Vec<PageSize>,
    /// Raster resolution permitted for printing, or None if printing is disabled.
    pub print_dpi: Option<u32>,
    pub fingerprint: Option<history::Fingerprint>,
}

pub const MATCH_LIMIT: usize = 50_000;

#[derive(Clone, PartialEq, Eq)]
pub struct SearchQuery {
    pub id: u64,
    pub text: Arc<str>,
    pub match_case: bool,
    pub whole_word: bool,
}

#[derive(Debug)]
pub enum OpenError {
    Password,
    Failed(String),
}

/// Implementations and their handles never leave the document thread.
pub trait DocumentEngine {
    fn open(&mut self, path: &Path, password: Option<&str>) -> Result<Document, OpenError>;
    fn measure(&self, first: usize, count: usize) -> Result<Vec<PageSize>>;
    fn bookmarks(&self) -> Result<Vec<Bookmark>>;
    fn locate(&self, target: Destination) -> Result<PageOffset>;
    fn render(&self, spec: RenderSpec) -> Result<PageBitmap>;
    fn select(&self, selection: SelectionRequest) -> Result<Selection>;
    fn search(&self, page: usize, query: &SearchQuery, limit: usize) -> Result<Vec<SearchMatch>>;
    fn close(&mut self);
}

#[derive(Default, Clone)]
pub struct Intent {
    pub session: u64,
    pub open: Option<Arc<OpenFile>>,
    pub bookmarks: bool,
    pub locate: Option<(u64, Destination)>,
    /// Ordered visible pages, thumbnails, then at most two neighbours.
    pub missing: Vec<RenderSpec>,
    pub selection: Option<(u64, SelectionRequest)>,
    pub search: Option<SearchQuery>,
}

pub enum Event {
    Opened(Result<Document, OpenError>),
    Bookmarks(Result<Vec<Bookmark>>),
    Located(u64, Result<PageOffset>),
    Measured(usize, Result<Vec<PageSize>>),
    Rendered(RenderSpec, Result<PageBitmap>),
    Selected(u64, Result<Selection>),
    SelectionTranslated(translation::RequestId, translation::Response),
    Searched(u64, usize, Result<Vec<SearchMatch>>),
    Closed,
    Unavailable(String),
}

enum Job {
    Open(Arc<OpenFile>),
    Bookmarks,
    Locate(u64, Destination),
    Measure(usize, usize),
    Render(RenderSpec),
    Select(u64, SelectionRequest),
    Search(SearchQuery, usize, usize),
    Close,
}

enum Call {
    View(u64, Job, oneshot::Sender<Event>),
    Print {
        session: u64,
        page: usize,
        rotation: Rotation,
        max_edge: u32,
        reply: oneshot::Sender<Result<PageBitmap>>,
    },
}

/// One page at a time from the open document. No file reopen, cached screen
/// raster, password copy or PDFium handle on the printer thread.
pub struct PrintSource {
    session: u64,
    calls: mpsc::WeakSender<Call>,
}

impl PrintSource {
    pub fn page(&self, page: usize, rotation: Rotation) -> Result<PageBitmap> {
        self.render(page, rotation, reader_core::MAX_EDGE)
    }

    pub fn render(&self, page: usize, rotation: Rotation, max_edge: u32) -> Result<PageBitmap> {
        let (reply, result) = oneshot::channel();
        let calls = self.calls.upgrade().context("文档线程已关闭")?;
        calls
            .blocking_send(Call::Print {
                session: self.session,
                page,
                rotation,
                max_edge,
                reply,
            })
            .map_err(|_| anyhow::anyhow!("文档线程已关闭"))?;
        result.blocking_recv().context("文档线程已关闭")?
    }
}

fn print_page(
    engine: &impl DocumentEngine,
    page: usize,
    rotation: Rotation,
    dpi: u32,
    max_edge: u32,
) -> Result<PageBitmap> {
    let sizes = engine.measure(page, 1)?;
    let size = rotation.size(*sizes.first().context("无法读取打印页面尺寸")?);
    let scale = (dpi as f64 / 72.).min(max_edge as f64 / size.w.max(size.h));
    // Like thumbnails, printed pages need no text hit map.
    let (mut spec, _) = RenderSpec::fit(page, size.w * scale, size.h * scale, MAX_PAGE_BYTES, true);
    spec.rotation = rotation;
    engine.render(spec)
}

pub struct Worker(mpsc::Receiver<Call>);

impl Worker {
    pub fn run(mut self, engine: &mut impl DocumentEngine) {
        let mut printable = None;
        while let Some(call) = self.0.blocking_recv() {
            let (session, job, reply) = match call {
                Call::View(session, job, reply) => (session, job, reply),
                Call::Print {
                    session,
                    page,
                    rotation,
                    max_edge,
                    reply,
                } => {
                    let result = match printable {
                        Some((id, dpi)) if id == session => {
                            print_page(engine, page, rotation, dpi, max_edge)
                        }
                        _ => Err(anyhow::anyhow!("文档已切换或不允许打印")),
                    };
                    let _ = reply.send(result);
                    continue;
                }
            };
            let event = match job {
                Job::Open(file) => {
                    engine.close();
                    let opened = engine.open(&file.path, file.password.as_deref());
                    printable = opened
                        .as_ref()
                        .ok()
                        .and_then(|doc| doc.print_dpi)
                        .map(|dpi| (session, dpi));
                    Event::Opened(opened)
                }
                Job::Close => {
                    printable = None;
                    engine.close();
                    Event::Closed
                }
                Job::Measure(first, n) => Event::Measured(first, engine.measure(first, n)),
                Job::Bookmarks => Event::Bookmarks(engine.bookmarks()),
                Job::Locate(id, target) => Event::Located(id, engine.locate(target)),
                Job::Render(spec) => Event::Rendered(spec, engine.render(spec)),
                Job::Select(rev, selection) => Event::Selected(rev, engine.select(selection)),
                Job::Search(query, page, limit) => {
                    Event::Searched(query.id, page, engine.search(page, &query, limit))
                }
            };
            if reply.send(event).is_err() {
                break;
            }
        }
        engine.close();
    }
}

#[derive(Default)]
struct Planner {
    session: u64,
    sent: Vec<RenderSpec>,
    revision: u64,
    bookmarks_sent: bool,
    navigation: u64,
    search_id: Option<u64>,
    search_page: usize,
    matches: usize,
    measured: usize,
    count: usize,
}

impl Planner {
    fn next(&mut self, request: &Intent) -> Option<Job> {
        if self.session != request.session {
            *self = Self {
                session: request.session,
                ..Self::default()
            };
            return Some(request.open.clone().map_or(Job::Close, Job::Open));
        }
        if self.count == 0 {
            return None;
        }
        if let Some((id, target)) = request.locate
            && self.navigation != id
        {
            self.navigation = id;
            return Some(Job::Locate(id, target));
        }
        if let Some((rev, selection)) = request.selection
            && self.revision != rev
        {
            self.revision = rev;
            return Some(Job::Select(rev, selection));
        }
        if request.bookmarks && !self.bookmarks_sent {
            self.bookmarks_sent = true;
            return Some(Job::Bookmarks);
        }
        // Suppress results that have been sent but are not yet consumed by the window.
        self.sent.retain(|key| request.missing.contains(key));
        if let Some(&spec) = request
            .missing
            .iter()
            .find(|spec| !self.sent.contains(spec))
        {
            self.sent.push(spec);
            return Some(Job::Render(spec));
        }
        if self.measured < self.count {
            let n = (self.count - self.measured).min(128);
            let first = self.measured;
            self.measured += n;
            return Some(Job::Measure(first, n));
        }
        // Yield between pages so opening another file, scrolling or typing
        // a new query never waits for a full document scan.
        if let Some(query) = &request.search {
            if self.search_id != Some(query.id) {
                self.search_id = Some(query.id);
                self.search_page = 0;
                self.matches = 0;
            }
            if self.search_page < self.count && self.matches < MATCH_LIMIT {
                let page = self.search_page;
                self.search_page += 1;
                return Some(Job::Search(query.clone(), page, MATCH_LIMIT - self.matches));
            }
        }
        None
    }
}

pub type Updates = mpsc::Receiver<(u64, Event)>;
pub struct Commands {
    pub viewport: watch::Sender<Intent>,
    pub translate: translation::Translator,
    /// Independent network requests share the reader's Tokio runtime.
    pub background: tokio::runtime::Handle,
    calls: mpsc::WeakSender<Call>,
}

impl Commands {
    pub fn print_source(&self, session: u64) -> PrintSource {
        PrintSource {
            session,
            calls: self.calls.clone(),
        }
    }
}

pub fn start(
    run: impl FnOnce(Worker) -> Result<()> + Send + 'static,
    provider: impl translation::TranslationProvider,
) -> (Commands, Updates, thread::JoinHandle<()>) {
    let (viewport, mut latest) = watch::channel(Intent::default());
    let (translate, translations) = mpsc::channel(2);
    let (calls, queue) = mpsc::channel::<Call>(1);
    let scheduler = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("create reader runtime");
    let commands = Commands {
        viewport,
        translate: translation::Translator(translate),
        background: scheduler.handle().clone(),
        calls: calls.downgrade(),
    };
    let (events, updates) = mpsc::channel(2);
    let report = events.clone();
    let worker = thread::Builder::new()
        .name("pdfium".into())
        .spawn(move || {
            if let Err(err) = run(Worker(queue)) {
                let _ = report.blocking_send((0, Event::Unavailable(err.to_string())));
            }
        })
        .expect("start PDFium");
    let runtime = thread::Builder::new()
        .name("reader".into())
        .spawn(move || {
            scheduler.block_on(async move {
                tokio::spawn(translation::serve(provider, translations, events.clone()));
                let mut planner = Planner::default();
                loop {
                    let next = planner.next(&latest.borrow_and_update());
                    let Some(job) = next else {
                        tokio::select! {
                            changed = latest.changed() => if changed.is_err() { break; },
                            _ = events.closed() => break,
                            _ = calls.closed() => break,
                        }
                        continue;
                    };
                    let (reply, result) = oneshot::channel();
                    if calls
                        .send(Call::View(planner.session, job, reply))
                        .await
                        .is_err()
                    {
                        break;
                    }
                    let Ok(event) = result.await else { break };
                    if let Event::Opened(Ok(doc)) = &event {
                        planner.measured = doc.first.len();
                        planner.count = doc.count;
                    }
                    let current = {
                        let live = latest.borrow();
                        live.session == planner.session
                            && match &event {
                                Event::Selected(rev, _) => {
                                    live.selection.is_some_and(|(id, _)| id == *rev)
                                }
                                Event::Rendered(key, _) => live.missing.contains(key),
                                Event::Searched(id, _, result) => {
                                    planner.matches += result.as_ref().map_or(0, Vec::len);
                                    live.search.as_ref().is_some_and(|q| q.id == *id)
                                }
                                _ => true,
                            }
                    };
                    if current && events.send((planner.session, event)).await.is_err() {
                        break;
                    }
                }
            });
            let _ = worker.join();
        })
        .expect("start scheduler");
    (commands, updates, runtime)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_yields_to_render_and_restarts_on_revision_change() {
        let mut p = Planner {
            count: 3,
            measured: 3,
            ..Planner::default()
        };
        let mut request = Intent {
            search: Some(SearchQuery {
                id: 1,
                text: "a".into(),
                match_case: false,
                whole_word: false,
            }),
            ..Intent::default()
        };
        assert!(matches!(
            p.next(&request),
            Some(Job::Search(_, 0, MATCH_LIMIT))
        ));
        request
            .missing
            .push(RenderSpec::fit(1, 90., 120., 200_000, false).0);
        assert!(matches!(p.next(&request), Some(Job::Render(_))));
        assert!(matches!(p.next(&request), Some(Job::Search(_, 1, _))));
        let query = request.search.as_mut().unwrap();
        query.id = 2;
        query.whole_word = true;
        assert!(
            matches!(p.next(&request), Some(Job::Search(q, 0, _)) if q.id == 2 && q.whole_word)
        );
        p.matches = MATCH_LIMIT;
        assert!(p.next(&request).is_none());
        request.search = None;
        p.matches = 0;
        assert!(p.next(&request).is_none());
    }

    #[test]
    fn bookmarks_are_lazy_and_requested_once_per_document() {
        let mut planner = Planner {
            count: 4,
            measured: 4,
            ..Planner::default()
        };
        let mut intent = Intent::default();
        assert!(planner.next(&intent).is_none());
        intent.bookmarks = true;
        assert!(matches!(planner.next(&intent), Some(Job::Bookmarks)));
        assert!(planner.next(&intent).is_none());
        let dest = Destination {
            page: 1,
            left: None,
            top: Some(123.),
        };
        intent.locate = Some((1, dest));
        assert!(matches!(planner.next(&intent), Some(Job::Locate(1, _))));
        assert!(planner.next(&intent).is_none());
        intent.session += 1;
        intent.open = Some(Arc::new(OpenFile {
            path: "next.pdf".into(),
            password: None,
        }));
        intent.locate = None;
        assert!(matches!(planner.next(&intent), Some(Job::Open(_))));
        planner.count = 8;
        assert!(matches!(planner.next(&intent), Some(Job::Bookmarks)));
    }

    #[test]
    fn newest_viewport_supersedes_prefetch_and_close_invalidates_results() {
        let key = |page| RenderSpec {
            page,
            w: 100,
            h: 120,
            thumbnail: false,
            rotation: Default::default(),
        };
        let mut p = Planner {
            count: 500,
            measured: 10,
            ..Planner::default()
        };
        let mut req = Intent {
            missing: vec![key(0), key(1)],
            ..Intent::default()
        };
        assert!(matches!(p.next(&req), Some(Job::Render(s)) if s==key(0)));
        req.missing = vec![key(120), key(119)];
        assert!(matches!(p.next(&req), Some(Job::Render(s)) if s==key(120)));
        assert!(matches!(p.next(&req), Some(Job::Render(s)) if s==key(119)));
        assert!(matches!(p.next(&req), Some(Job::Measure(10, 128))));
        req.session += 1;
        assert!(matches!(p.next(&req), Some(Job::Close)));
        assert!(p.next(&req).is_none());
    }
}
