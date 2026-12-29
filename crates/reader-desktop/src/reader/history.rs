use super::*;
use gpui_kit::component::{scroll::Scrollbar as ListScrollbar, tooltip::Tooltip};
use reader_app::history::Entry;
use std::ops::Range;

const RED: u32 = 0xbc393e;

pub(super) struct Panel {
    pub(super) store: History,
    entries: Vec<Entry>,
    scroll: UniformListScrollHandle,
    revision: u64,
    busy: bool,
    error: Option<&'static str>,
    pub visible: bool,
    pub confirming: bool,
}

impl Panel {
    pub fn new(store: History) -> Self {
        Self {
            store,
            entries: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            revision: 0,
            busy: false,
            error: None,
            visible: false,
            confirming: false,
        }
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.confirming = false;
    }
}

impl Reader {
    pub(super) fn toggle_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.history.visible {
            self.history.hide();
        } else {
            self.gesture = None;
            self.history.visible = true;
            self.history.scroll = UniformListScrollHandle::new();
            self.update_history(HistoryCommand::List, w, cx);
        }
        cx.notify();
    }

    pub(super) fn update_history(
        &mut self,
        command: HistoryCommand,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let h = &mut self.history;
        h.revision += 1;
        h.busy = true;
        h.confirming = false;
        h.error = None;
        let revision = h.revision;
        let reply = h.store.request(command);
        cx.spawn_in(w, async move |weak, cx| {
            let result = reply.await;
            let _ = weak.update_in(cx, |s, _, cx| {
                let h = &mut s.history;
                if h.revision != revision {
                    return;
                }
                h.busy = false;
                match result {
                    Ok(entries) => {
                        #[cfg(feature = "ui-test")]
                        eprintln!("history_count={}", entries.len());
                        h.entries = entries;
                    }
                    Err(_) => {
                        h.error = Some("无法读写历史记录，请检查本地数据目录权限或稍后重试。")
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reopen(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        // Checking a disconnected drive may block. Keep the current document
        // open while the check runs and ignore it if the panel was dismissed.
        let revision = self.history.revision;
        self.history.busy = true;
        let check = cx
            .background_executor()
            .spawn(async move { path.is_file().then_some(path) });
        cx.spawn_in(w, async move |weak, cx| {
            let path = check.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                if s.history.revision != revision || !s.history.visible {
                    return;
                }
                s.history.busy = false;
                if let Some(path) = path {
                    s.change_file(Some(path), None, w, cx);
                } else {
                    s.history.error =
                        Some("找不到文件或无法访问。可删除这条记录，或重新选择文件。");
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn history_row(&self, entry: &Entry, cx: &Context<Self>) -> Div {
        let id = entry.id;
        let progress = if self.progress.as_ref().is_some_and(|p| p.id == id) {
            self.view.as_ref().map(|v| (v.current(), v.count()))
        } else {
            entry.progress
        };
        let path = entry.path.clone();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let folder = path.parent().unwrap_or(&path).display().to_string();
        let full_path = path.display().to_string();
        let enabled = !self.history.busy;
        let file = row()
            .id(("recent-file", id as u64))
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(p(13.))
            .child(
                row()
                    .size(p(36.))
                    .rounded(p(8.))
                    .flex_shrink_0()
                    .justify_center()
                    .bg(rgb(0xe9f2ff))
                    .text_color(rgb(BLUE))
                    .child(icon("file-text", 19.)),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(p(3.))
                    .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                    .child(
                        div()
                            .truncate()
                            .text_size(p(12.))
                            .text_color(rgb(MUTED))
                            .child(folder),
                    ),
            )
            .child(
                column()
                    .items_end()
                    .gap(p(3.))
                    .flex_shrink_0()
                    .text_size(p(12.))
                    .text_color(rgb(MUTED))
                    .when_some(progress, |d, (page, count)| {
                        d.child(div().text_color(rgb(BLUE)).child(format!(
                            "第 {} / {} 页",
                            page + 1,
                            count
                        )))
                    })
                    .child(entry.opened_at.clone()),
            )
            .tooltip(move |w, cx| Tooltip::new(full_path.clone()).build(w, cx))
            .when(enabled && !self.unavailable, |d| {
                d.cursor_pointer()
                    .on_click(cx.listener(move |s, _, w, cx| s.reopen(path.clone(), w, cx)))
            });
        let remove = row()
            .id(("remove-history", id as u64))
            .size(p(30.))
            .rounded(p(6.))
            .flex_shrink_0()
            .justify_center()
            .text_color(rgb(MUTED))
            .child(icon("trash", 16.))
            .tooltip(|w, cx| Tooltip::new("删除这条历史记录，保留原 PDF 文件").build(w, cx))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(|s| s.bg(rgb(0xffeaea)).text_color(rgb(RED)))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.update_history(HistoryCommand::Remove(id), w, cx)
                    }))
            });
        row()
            .w_full()
            .h(p(66.))
            .px(p(21.))
            .gap(p(16.))
            .border_b_1()
            .border_color(rgb(0xeff3f8))
            .hover(|s| s.bg(rgb(0xf3f8ff)))
            .child(file)
            .child(remove)
    }

    fn history_content(&self, cx: &Context<Self>) -> Div {
        let h = &self.history;
        let body = column().relative().flex_1().min_h_0();
        let Some(latest) = h.entries.first() else {
            let label = if h.busy {
                "正在读取历史记录…"
            } else if h.error.is_some() {
                "暂时无法显示历史记录"
            } else {
                "暂无历史记录"
            };
            return body
                .items_center()
                .justify_center()
                .gap(p(12.))
                .text_color(rgb(MUTED))
                .child(icon("file-clock", 36.))
                .child(label);
        };
        if h.confirming {
            let last_id = latest.id;
            let cancel = row()
                .id("cancel-clear")
                .h(p(34.))
                .px(p(18.))
                .rounded(p(6.))
                .border_1()
                .border_color(rgb(LINE))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0xeaf2fa)))
                .child("取消")
                .on_click(cx.listener(|s, _, _, cx| {
                    s.history.confirming = false;
                    cx.notify();
                }));
            let clear = row()
                .id("confirm-clear")
                .h(p(34.))
                .px(p(18.))
                .rounded(p(6.))
                .bg(rgb(RED))
                .text_color(rgb(0xffffff))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0xa42831)))
                .child("确认清空")
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.update_history(HistoryCommand::ClearThrough(last_id), w, cx)
                }))
                .test_support();
            return body
                .items_center()
                .justify_center()
                .gap(p(12.))
                .child(
                    div()
                        .text_size(p(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("清空全部 {} 条历史记录？", h.entries.len())),
                )
                .child(
                    div()
                        .text_color(rgb(MUTED))
                        .child("将同时清除阅读进度，原 PDF 文件会保留。"),
                )
                .child(row().mt(p(10.)).gap(p(12.)).child(cancel).child(clear));
        }
        body.child(
            uniform_list(
                "recent-files",
                h.entries.len(),
                cx.processor(|s, range: Range<usize>, _, cx| {
                    range
                        .map(|ix| s.history_row(&s.history.entries[ix], cx))
                        .collect()
                }),
            )
            .size_full()
            .track_scroll(&h.scroll),
        )
        .child(ListScrollbar::vertical(&h.scroll))
    }

    pub(super) fn history_panel(&self, cx: &Context<Self>) -> Div {
        let h = &self.history;
        let title = row()
            .gap(p(10.))
            .h(p(60.))
            .px(p(21.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(LINE))
            .child(div().text_color(rgb(BLUE)).child(icon("file-clock", 21.)))
            .child(
                div()
                    .text_size(p(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("历史记录"),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(p(12.))
                    .text_color(rgb(MUTED))
                    .child(format!("{} 个文件", h.entries.len())),
            )
            .when(!h.confirming && !h.entries.is_empty() && !h.busy, |d| {
                d.child(
                    row()
                        .id("clear-history")
                        .h(p(30.))
                        .px(p(10.))
                        .rounded(p(5.))
                        .text_size(p(13.))
                        .text_color(rgb(RED))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(0xffeeee)))
                        .child("清空记录")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.history.confirming = true;
                            cx.notify();
                        }))
                        .test_support(),
                )
            })
            .child(
                row()
                    .id("close-history")
                    .size(p(29.))
                    .rounded(p(5.))
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0xeaf2fa)))
                    .child(icon("close", 17.))
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_history(w, cx))),
            );
        let error = h.error.map(|message| {
            row()
                .id("history-error")
                .role(Role::Label)
                .aria_label(message)
                .aria_value(message)
                .h(p(42.))
                .px(p(21.))
                .flex_shrink_0()
                .bg(rgb(PAPER))
                .border_t_1()
                .border_color(rgb(LINE))
                .text_size(p(12.))
                .text_color(rgb(RED))
                .child(message)
                .test_support()
        });
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(p(18.))
            .child(
                div()
                    .id("history-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .bg(rgba(0x142e4b48))
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_history(w, cx))),
            )
            .child(
                column()
                    .occlude()
                    .size_full()
                    .max_w(p(710.))
                    .max_h(p(498.))
                    .rounded(p(12.))
                    .overflow_hidden()
                    .shadow_lg()
                    .bg(rgb(0xffffff))
                    .child(title)
                    .child(self.history_content(cx))
                    .children(error),
            )
    }
}
