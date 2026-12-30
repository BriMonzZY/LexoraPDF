mod cache;
mod canvas;
mod controls;
mod directory;
mod find;
mod history;
mod popup;
mod printing;
mod progress;
mod settings;
mod theme;
mod translation;
mod ui;

use crate::APP_NAME;
use cache::{Cache, Frame};
use directory::{Directory, HEADER, Tab};
use gpui_kit::{
    component::{
        Icon, Sizable, TitleBar,
        input::{Input, InputEvent, InputState},
    },
    prelude::*,
    *,
};
use reader_app::history::{Command as HistoryCommand, History};
use reader_app::settings::{Preferences, ThemePreference};
use reader_app::translation::{SelectionTranslation, State as TranslationState};
use reader_app::{Commands, Event, Intent, OpenError, OpenFile, Updates};
use reader_core::{DragPreview, Hit, RenderSpec, Selection, SelectionRequest};
use reader_view_logic::{Layout, Outline, Scrollbar, Zoom};
use std::{path::PathBuf, sync::Arc, time::Instant};
use theme::{Palette, palette};

const TITLE_BAR_HEIGHT: f64 = 48.;
const TOOLBAR_HEIGHT: f64 = 36.;
const TOP: f64 = TITLE_BAR_HEIGHT + TOOLBAR_HEIGHT;
const FIND_HEIGHT: f64 = 43.;
const FOOT: f64 = 29.;
const PAD: f64 = 12.;
const ROW: f64 = 158.;
const BAR_HIT: f64 = 13.;

fn p(n: f64) -> Pixels {
    px(n as f32)
}
fn num(n: Pixels) -> f64 {
    f32::from(n) as f64
}
fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn column() -> Div {
    div().flex().flex_col()
}
fn icon(name: &'static str, n: f64) -> Icon {
    Icon::default().path(format!("icons/{name}.svg")).size(p(n))
}

#[derive(Clone, Copy, PartialEq)]
enum ScrollTarget {
    Directory,
    Vertical,
    Horizontal,
}

impl ScrollTarget {
    fn bar(self, v: &Layout, directory: &Directory) -> Option<Scrollbar> {
        match self {
            Self::Directory => directory.bar(v),
            Self::Vertical => Scrollbar::new(v.height, v.content_h, v.y),
            Self::Horizontal => Scrollbar::new(v.width, v.content_w, v.x),
        }
    }

    fn cursor(self, x: f64, y: f64) -> f64 {
        match self {
            Self::Directory => y - HEADER,
            Self::Horizontal => x,
            Self::Vertical => y,
        }
    }
}

#[derive(Clone, Copy)]
enum Gesture {
    Selecting { anchor: Hit, origin: Point<Pixels> },
    Pan(Point<Pixels>),
    Bar { target: ScrollTarget, offset: f64 },
    ResizeDirectory { offset: f64 },
    DragTranslation(popup::Drag),
}

pub struct Reader {
    commands: Commands,
    history: history::Panel,
    settings: settings::Panel,
    find: find::Panel,
    printing: printing::State,
    session: u64,
    file: Option<PathBuf>,
    view: Option<Layout>,
    pending_view: Option<Layout>,
    progress: Option<progress::Tracker>,
    cache: Cache,
    wanted: Vec<RenderSpec>,
    failed: Vec<RenderSpec>,
    dpi: f64,
    limited: bool,
    sidebar: bool,
    directory: Directory,
    current: usize,
    page_input: Entity<InputState>,
    password: Entity<InputState>,
    locked: bool,
    focus: FocusHandle,
    problem: Option<String>,
    unavailable: bool,
    gesture: Option<Gesture>,
    selection_request: Option<SelectionRequest>,
    preview: Option<DragPreview>,
    revision: u64,
    resolved: u64,
    copy_when_ready: bool,
    selection: Selection,
    copied: bool,
    auto_translate: bool,
    auto_translate_pref: bool,
    translate_when_ready: bool,
    translation: SelectionTranslation,
    popup_placement: popup::Placement,
    translation_copied: bool,
    #[cfg(feature = "ui-test")]
    selection_started: Instant,
    #[cfg(feature = "ui-test")]
    selection_sent: Instant,
    started: Instant,
    first_frame: bool,
    settle: Option<Task<()>>,
    _events: Task<()>,
}

impl Reader {
    pub fn new(
        path: Option<PathBuf>,
        (commands, mut updates): (Commands, Updates),
        history: History,
        preferences: Preferences,
        initial_theme: Result<ThemePreference>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Restore the test scale after native resize events, between frames.
        // This does not change the user's Windows display settings.
        #[cfg(feature = "ui-test")]
        if let Ok(value) = std::env::var("LEXORA_TEST_SCALE")
            && let Ok(scale) = value.parse::<f32>()
            && (1.0..=3.0).contains(&scale)
        {
            window.set_scale_factor(scale);
            cx.observe_window_bounds(window, move |_, w, _| w.set_scale_factor(scale))
                .detach();
        }
        let settings = settings::Panel::new(preferences, initial_theme, window, cx);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let page_input = cx.new(|cx| {
            InputState::new(window, cx)
                .validate(|s, _| s.len() <= 7 && s.bytes().all(|ch| ch.is_ascii_digit()))
        });
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("输入文档密码")
        });
        cx.subscribe_in(
            &page_input,
            window,
            |s, field, event: &InputEvent, w, cx| match event {
                InputEvent::PressEnter { .. } => {
                    if let Ok(page) = field.read(cx).value().parse::<usize>()
                        && let Some(v) = &mut s.view
                    {
                        v.jump(page.saturating_sub(1));
                    }
                    w.focus(&s.focus, cx);
                    s.current = usize::MAX;
                    cx.notify();
                }
                InputEvent::Blur => {
                    s.current = usize::MAX;
                    cx.notify();
                }
                InputEvent::Focus => field.update(cx, |input, cx| input.select_all(w, cx)),
                _ => {}
            },
        )
        .detach();
        cx.subscribe_in(&password, window, |s, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.unlock(w, cx);
            }
        })
        .detach();
        let events = cx.spawn_in(window, async move |weak, cx| {
            while let Some((id, event)) = updates.recv().await {
                if weak
                    .update_in(cx, |s, w, cx| s.receive(id, event, w, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let mut s = Self {
            commands,
            history: history::Panel::new(history),
            settings,
            find: find::Panel::new(window, cx),
            printing: printing::State::default(),
            session: 0,
            file: None,
            view: None,
            pending_view: None,
            progress: None,
            cache: Cache::default(),
            wanted: vec![],
            failed: vec![],
            dpi: 1.,
            limited: false,
            sidebar: true,
            directory: Directory::default(),
            current: usize::MAX,
            page_input,
            password,
            locked: false,
            focus,
            problem: None,
            unavailable: false,
            gesture: None,
            selection_request: None,
            preview: None,
            revision: 0,
            resolved: 0,
            copy_when_ready: false,
            selection: Selection::default(),
            copied: false,
            auto_translate: false,
            auto_translate_pref: true,
            translate_when_ready: false,
            translation: SelectionTranslation::default(),
            popup_placement: popup::Placement::default(),
            translation_copied: false,
            #[cfg(feature = "ui-test")]
            selection_started: Instant::now(),
            #[cfg(feature = "ui-test")]
            selection_sent: Instant::now(),
            started: Instant::now(),
            first_frame: false,
            settle: None,
            _events: events,
        };
        s.change_file(path, None, window, cx);
        s
    }

    fn document_name(&self) -> Option<String> {
        self.file
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|f| f.to_string_lossy().into_owned())
    }

    fn change_file(
        &mut self,
        path: Option<PathBuf>,
        password: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.unavailable {
            return;
        }
        self.finish_reading();
        self.printing = printing::State::default();
        self.pending_view = None;
        self.session += 1;
        self.history.hide();
        self.find.close(window, cx);
        self.cache.clear(window);
        self.settle = None;
        self.wanted.clear();
        self.failed.clear();
        self.locked = false;
        self.reset_selection();
        self.translation = SelectionTranslation::default();
        self.problem = None;
        self.file = path;
        self.current = usize::MAX;
        self.view = None;
        self.directory.clear_document();
        self.started = Instant::now();
        self.first_frame = false;
        self.password
            .update(cx, |input, cx| input.set_value("", window, cx));
        window.focus(&self.focus, cx);
        let title = self.document_name().map_or_else(
            || APP_NAME.to_owned(),
            |name| format!("{name} - {APP_NAME}"),
        );
        window.set_window_title(&title);
        let open = self
            .file
            .clone()
            .map(|path| Arc::new(OpenFile { path, password }));
        self.commands.viewport.send_replace(Intent {
            session: self.session,
            open,
            ..Intent::default()
        });
        if self.file.is_none() {
            // The history FIFO processes the final progress save before this list.
            self.update_history(HistoryCommand::List, window, cx);
        }
        cx.notify();
    }

    fn unlock(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let password = self.password.read(cx).value().to_string();
        self.change_file(self.file.clone(), Some(password), w, cx);
    }

    fn receive(&mut self, id: u64, event: Event, w: &mut Window, cx: &mut Context<Self>) {
        if id != self.session && !matches!(event, Event::Unavailable(_)) {
            return;
        }
        match event {
            Event::Opened(result) => {
                let tried_password = self
                    .commands
                    .viewport
                    .borrow()
                    .open
                    .as_ref()
                    .is_some_and(|f| f.password.is_some());
                self.commands.viewport.send_modify(|req| req.open = None);
                match result {
                    Ok(doc) => {
                        self.printing.allowed = doc.print_dpi.is_some();
                        self.begin_reading(doc, w, cx);
                    }
                    Err(OpenError::Password) => {
                        self.locked = true;
                        if tried_password {
                            self.problem = Some("密码不正确，请重试".into());
                        }
                        self.password.update(cx, |input, cx| input.focus(w, cx));
                    }
                    Err(OpenError::Failed(message)) => self.problem = Some(message),
                }
            }
            Event::Unavailable(message) => {
                self.problem = Some(message);
                self.unavailable = true;
            }
            Event::Bookmarks(result) => {
                if let Some(v) = &self.view {
                    self.directory.loaded(result, v);
                }
            }
            Event::Located(id, result) => {
                if let Some(v) = &mut self.view
                    && v.pending_location()
                        .is_some_and(|(pending, _)| pending == id)
                {
                    // If a destination is malformed, keep the page-level jump.
                    let offset = result.unwrap_or_default();
                    #[cfg(feature = "ui-test")]
                    eprintln!("located={} top={:.4}", v.current() + 1, offset.top);
                    v.resolve_location(id, offset);
                }
            }
            Event::Measured(first, result) => {
                if let Some(v) = self.view.as_mut().or(self.pending_view.as_mut()) {
                    match result {
                        Ok(sizes) => v.measure(first, &sizes),
                        Err(err) => self.problem = Some(err.to_string()),
                    }
                }
            }
            Event::Rendered(key, result) => {
                if !self.wanted.contains(&key) {
                    return;
                }
                match result {
                    Ok(bitmap) => {
                        self.cache.insert(bitmap, &self.wanted, w);
                        if !key.thumbnail && !self.first_frame {
                            self.first_frame = true;
                            #[cfg(feature = "ui-test")]
                            eprintln!("first_bitmap_ms={}", self.started.elapsed().as_millis());
                        }
                        #[cfg(feature = "ui-test")]
                        eprintln!(
                            "page={} width={} bytes={} peak={} released={}",
                            key.page + 1,
                            key.w,
                            self.cache.bytes,
                            self.cache.peak,
                            self.cache.released
                        );
                    }
                    Err(_) => {
                        self.failed.push(key);
                        self.problem = Some(format!("第 {} 页渲染失败", key.page + 1));
                    }
                }
            }
            Event::Searched(id, page, result) => {
                if let Some(v) = &mut self.view
                    && self.find.receive(id, page, result.ok(), v)
                {
                    cx.notify();
                }
                return;
            }
            Event::SelectionTranslated(key, result) => {
                let accepted =
                    key.revision == self.revision && self.translation.finish(key, result);
                #[cfg(feature = "ui-test")]
                eprintln!("translation_reply={} accepted={accepted}", key.request);
                if !accepted {
                    return;
                }
            }
            Event::Selected(rev, result) if self.revision == rev => match result {
                Ok(selection) => {
                    #[cfg(feature = "ui-test")]
                    eprintln!(
                        "selected={} rects={} selection_ms={}",
                        selection.text.chars().count(),
                        selection.boxes.len(),
                        self.selection_sent.elapsed().as_millis()
                    );
                    self.preview = None;
                    self.selection = selection;
                    self.resolved = rev;
                    if std::mem::take(&mut self.translate_when_ready) {
                        self.translate_selection();
                    }
                    if self.copy_when_ready {
                        self.command(controls::Action::Copy, w, cx);
                    }
                }
                Err(err) => {
                    self.reset_selection();
                    self.problem = Some(err.to_string());
                }
            },
            _ => return,
        }
        cx.notify();
    }

    fn dimensions(&mut self, w: &Window) -> (f64, f64) {
        let size = w.viewport_size();
        self.directory.fit_to(num(size.width) - 2. * PAD);
        (
            (num(size.width) - self.left() - PAD).max(1.),
            (num(size.height) - self.top() - FOOT).max(1.),
        )
    }

    fn top(&self) -> f64 {
        TOP + if self.find.visible { FIND_HEIGHT } else { 0. }
    }

    fn left(&self) -> f64 {
        PAD + if self.sidebar {
            self.directory.width()
        } else {
            0.
        }
    }

    fn thumb_pages(&self, v: &Layout) -> std::ops::Range<usize> {
        let start = (self.directory.y() / ROW).floor() as usize;
        start..(start + ((v.height - HEADER) / ROW).ceil() as usize + 1).min(v.count())
    }

    fn thumb(&self, v: &Layout, i: usize) -> (f64, f64) {
        let size = v.size(i);
        let scale = (105. / size.w).min(122. / size.h);
        (size.w * scale, size.h * scale)
    }

    fn prepare(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (width, height) = self.dimensions(w);
        self.dpi = w.scale_factor() as f64;
        let Some(v) = &mut self.view else { return };
        v.resize(width, height);
        let current = v.current();
        if self.current != current {
            self.current = current;
            #[cfg(feature = "ui-test")]
            eprintln!("current_page={}", current + 1);
            self.page_input.update(cx, |field, cx| {
                field.set_value((current + 1).to_string(), w, cx)
            });
            self.directory.follow(current, v.height);
        }
        self.directory.clamp_scroll(v);
        let v = self.view.as_ref().unwrap();
        let visible = v.visible();
        self.cache.trim(visible.clone(), w);
        self.limited = false;
        let mut wanted = Vec::new();
        for i in visible.clone() {
            let (spec, limited) = v.raster(i, self.dpi);
            self.limited |= limited;
            wanted.push(spec);
        }
        if self.sidebar && self.directory.tab == Tab::Thumbnails {
            for i in self.thumb_pages(v) {
                let (w, h) = self.thumb(v, i);
                let mut spec = RenderSpec::fit(i, w * self.dpi, h * self.dpi, 1024 * 1024, true).0;
                spec.rotation = v.rotation(i);
                wanted.push(spec);
            }
        }
        if visible.end < v.count() {
            wanted.push(v.raster(visible.end, self.dpi).0);
        }
        if visible.start > 0 {
            wanted.push(v.raster(visible.start - 1, self.dpi).0);
        }
        // During a wheel burst GPUI scales the current frame. Only ask PDFium
        // for its replacement once the target has stopped changing.
        if wanted.iter().any(|new| {
            !new.thumbnail
                && self.wanted.iter().any(|old| {
                    !old.thumbnail
                        && old.page == new.page
                        && old.rotation == new.rotation
                        && old != new
                })
        }) {
            let timer = cx
                .background_executor()
                .timer(std::time::Duration::from_millis(65));
            self.settle = Some(cx.spawn_in(w, async move |weak, cx| {
                timer.await;
                let _ = weak.update_in(cx, |s, _, cx| {
                    s.settle = None;
                    cx.notify();
                });
            }));
        }
        self.wanted = wanted;
        self.failed.retain(|key| self.wanted.contains(key));
        let missing: Vec<_> = self
            .wanted
            .iter()
            .copied()
            .filter(|k| {
                self.settle.is_none() || k.thumbnail || self.cache.get(k.page, false).is_none()
            })
            .filter(|k| !self.cache.contains(*k) && !self.failed.contains(k))
            .collect();
        // Coalesce mouse moves before doing any geometry work. Revisit an
        // incomplete preview as new pages arrive during a cross-page drag.
        if self.resolved != self.revision
            && let Some(SelectionRequest::Drag { anchor, head }) = self.selection_request
            && self.preview.as_ref().is_none_or(|p| p.characters.is_none())
        {
            self.preview = DragPreview::new(anchor, head, |page| {
                self.cache.get(page, false).map(|frame| &frame.text)
            });
        }
        // Resolve the exact range on release (or explicit copy), keeping
        // the preview until it arrives. Cache misses use the normal worker.
        let previewing = self.preview.is_some()
            && matches!(self.gesture, Some(Gesture::Selecting { .. }))
            && !self.copy_when_ready;
        let selection = self.selection_request.map(|d| (self.revision, d));
        let bookmarks = self.sidebar && self.directory.needs_bookmarks();
        let locate = v.pending_location();
        let search = self.find.query.clone();
        self.commands.viewport.send_if_modified(|req| {
            // The planner dispatches a revision only once. If we already sent
            // it on a cache miss, don't cancel it when its page arrives.
            let selection = selection.filter(|_| !previewing || req.selection == selection);
            #[cfg(feature = "ui-test")]
            if selection.is_some() && req.selection != selection {
                self.selection_sent = Instant::now();
                if std::env::var_os("LEXORA_TEST_SELECTION").is_some() {
                    eprintln!("selection_dispatch={}", self.revision);
                }
            }
            if req.missing == missing
                && req.selection == selection
                && req.bookmarks == bookmarks
                && req.locate == locate
                && req.search == search
            {
                return false;
            }
            req.bookmarks = bookmarks;
            req.locate = locate;
            req.search = search;
            req.missing = missing;
            req.selection = selection;
            true
        });
        self.watch_progress(w, cx);
    }
}
