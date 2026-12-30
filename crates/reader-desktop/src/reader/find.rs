use super::*;
use reader_app::{MATCH_LIMIT, SearchQuery};
use reader_core::SearchMatch;
use std::time::Duration;

pub(super) struct Panel {
    pub input: Entity<InputState>,
    pub visible: bool,
    pub match_case: bool,
    pub whole_word: bool,
    pub query: Option<SearchQuery>,
    pub matches: Vec<SearchMatch>,
    pub active: usize,
    revision: u64,
    scanned: usize,
    errors: usize,
    debounce: Option<Task<()>>,
}

impl Panel {
    pub fn new(w: &mut Window, cx: &mut Context<Reader>) -> Self {
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("在此文档中搜索"));
        cx.subscribe_in(&input, w, |s, _, event: &InputEvent, w, cx| {
            if !s.find.visible {
                return;
            }
            match event {
                InputEvent::Change => s.find.start(w, cx),
                InputEvent::PressEnter { shift, .. } => {
                    if let Some(v) = &mut s.view {
                        s.find.step(*shift, v);
                        cx.notify();
                    }
                }
                _ => {}
            }
        })
        .detach();
        Self {
            input,
            visible: false,
            match_case: false,
            whole_word: false,
            query: None,
            matches: Vec::new(),
            active: 0,
            revision: 0,
            scanned: 0,
            errors: 0,
            debounce: None,
        }
    }

    pub fn show(&mut self, w: &mut Window, cx: &mut Context<Reader>) {
        self.visible = true;
        self.input.update(cx, |input, cx| {
            input.focus(w, cx);
            input.select_all(w, cx);
        });
    }

    fn reset(&mut self) {
        self.revision += 1;
        self.debounce = None;
        self.query = None;
        self.matches.clear();
        self.active = 0;
        self.scanned = 0;
        self.errors = 0;
    }

    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Reader>) {
        if self.visible {
            self.visible = false;
            self.reset();
            self.input
                .update(cx, |input, cx| input.set_value("", w, cx));
            #[cfg(feature = "ui-test")]
            eprintln!("search_closed");
        }
    }

    pub fn start(&mut self, w: &mut Window, cx: &mut Context<Reader>) {
        // Invalidate in-flight results immediately, before the next scan starts.
        self.reset();
        cx.notify();
        let value = self.input.read(cx).value();
        let text = value.trim();
        if text.is_empty() {
            return;
        }
        let query = SearchQuery {
            id: self.revision,
            text: text.into(),
            match_case: self.match_case,
            whole_word: self.whole_word,
        };
        let timer = cx.background_executor().timer(Duration::from_millis(140));
        self.debounce = Some(cx.spawn_in(w, async move |weak, cx| {
            timer.await;
            let _ = weak.update_in(cx, |s, _, cx| {
                if s.find.revision == query.id {
                    s.find.query = Some(query);
                    s.find.debounce = None;
                    cx.notify();
                }
            });
        }));
    }

    pub fn receive(
        &mut self,
        id: u64,
        page: usize,
        found: Option<Vec<SearchMatch>>,
        v: &mut Layout,
    ) -> bool {
        if id != self.revision || self.query.is_none() {
            return false;
        }
        self.scanned = page + 1;
        let was_empty = self.matches.is_empty();
        if let Some(mut found) = found {
            self.matches.append(&mut found);
        } else {
            self.errors += 1;
        }
        let first = was_empty && !self.matches.is_empty();
        if first {
            self.reveal(v);
        }
        let done = self.scanned == v.count() || self.matches.len() == MATCH_LIMIT;
        #[cfg(feature = "ui-test")]
        if done {
            eprintln!(
                "search_done={} pages={} errors={} case={} whole_word={}",
                self.matches.len(),
                self.scanned,
                self.errors,
                self.match_case,
                self.whole_word
            );
        }
        // Coalesce progress redraws, but paint visible hits as soon as they arrive.
        done || first || self.scanned.is_multiple_of(16) || v.visible().contains(&page)
    }

    fn reveal(&self, v: &mut Layout) {
        let hit = &self.matches[self.active];
        v.reveal(hit.boxes[0]);
        #[cfg(feature = "ui-test")]
        eprintln!("search_result={} page={}", self.active + 1, hit.page + 1);
    }

    pub fn step(&mut self, backwards: bool, v: &mut Layout) {
        let count = self.matches.len();
        if count > 0 {
            self.active = (self.active + if backwards { count - 1 } else { 1 }) % count;
            self.reveal(v);
        }
    }

    pub fn status(&self, pages: usize) -> String {
        if self.debounce.is_some() {
            return "正在搜索…".into();
        }
        if self.query.is_none() {
            return String::new();
        }
        let n = self.matches.len();
        let count = if n > 0 {
            format!("{} / {n}", self.active + 1)
        } else {
            String::new()
        };
        if n == MATCH_LIMIT {
            format!("{count}  已达上限")
        } else if self.scanned < pages {
            format!("{count}  搜索中 {}%", self.scanned * 100 / pages)
        } else if self.errors > 0 {
            format!("{count}  {} 页读取失败", self.errors)
        } else if n == 0 {
            "未找到匹配项".into()
        } else {
            count
        }
    }
}
