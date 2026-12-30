use super::*;
use gpui_kit::component::{scroll::Scrollbar as ListScrollbar, tooltip::Tooltip};
use reader_app::history::Entry;
use std::ops::Range;

pub(super) struct Panel {
    pub(super) store: History,
    entries: Vec<Entry>,
    scroll: UniformListScrollHandle,
    pending: Option<Task<()>>,
    opening: Option<Task<()>>,
    error: Option<&'static str>,
    pub overlay_open: bool,
    pub confirming: bool,
}

impl Panel {
    pub fn new(store: History) -> Self {
        Self {
            store,
            entries: Vec::new(),
            scroll: UniformListScrollHandle::new(),
            pending: None,
            opening: None,
            error: None,
            overlay_open: false,
            confirming: false,
        }
    }

    fn busy(&self) -> bool {
        self.pending.is_some() || self.opening.is_some()
    }

    pub fn hide(&mut self) {
        self.overlay_open = false;
        self.confirming = false;
        self.opening = None;
    }
}

impl Reader {
    pub(super) fn toggle_history(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.history.overlay_open {
            self.history.hide();
        } else {
            self.gesture = None;
            // On the welcome page Ctrl+H just refreshes the permanent list.
            self.history.overlay_open = self.file.is_some();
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
        if matches!(command, HistoryCommand::List) {
            h.scroll = UniformListScrollHandle::new();
        }
        h.opening = None;
        h.confirming = false;
        h.error = None;
        let reply = h.store.request(command);
        // Replacing the task drops a stale reply, while queued writes still finish.
        h.pending = Some(cx.spawn_in(w, async move |weak, cx| {
            let result = reply.await;
            let _ = weak.update_in(cx, |s, _, cx| {
                let h = &mut s.history;
                h.pending = None;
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
        }));
        cx.notify();
    }

    fn reopen(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        // A disconnected drive may block. Dismissing history or choosing another
        // action cancels the reopen without interrupting a sidebar list update.
        let check = cx
            .background_executor()
            .spawn(async move { path.is_file().then_some(path) });
        self.history.opening = Some(cx.spawn_in(w, async move |weak, cx| {
            let path = check.await;
            let _ = weak.update_in(cx, |s, w, cx| {
                s.history.opening = None;
                if let Some(path) = path {
                    s.change_file(Some(path), None, w, cx);
                } else {
                    s.history.error =
                        Some("找不到文件或无法访问。可删除这条记录，或重新选择文件。");
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn history_row(&self, entry: &Entry, cx: &Context<Self>) -> Stateful<Div> {
        let colors = palette(cx);
        let sidebar = !self.history.overlay_open;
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
        let enabled = !self.history.busy();
        let file = row()
            .id(("recent-file", id as u64))
            .role(Role::Button)
            .aria_label(name.clone())
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(p(if sidebar { 8. } else { 13. }))
            .child(
                row()
                    .size(p(if sidebar { 32. } else { 36. }))
                    .rounded(p(8.))
                    .flex_shrink_0()
                    .justify_center()
                    .bg(colors.selected)
                    .text_color(colors.accent)
                    .child(icon("file-text", 19.)),
            );
        let details = column()
            .flex_1()
            .min_w_0()
            .gap(p(3.))
            .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
            .child(
                div()
                    .truncate()
                    .text_size(p(12.))
                    .text_color(colors.muted)
                    .child(folder),
            );
        let pages = progress.map(|(page, count)| {
            div()
                .flex_shrink_0()
                .text_size(p(12.))
                .text_color(colors.accent)
                .child(format!("第 {} / {} 页", page + 1, count))
        });
        let date = div()
            .truncate()
            .text_size(p(12.))
            .text_color(colors.muted)
            .child(entry.opened_at.clone());
        let file = if sidebar {
            let tip: SharedString = format!("{}\n{}", path.display(), entry.opened_at).into();
            file.child(details.child(row().gap(p(8.)).children(pages).child(date)))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
        } else {
            file.child(details).child(
                column()
                    .items_end()
                    .gap(p(3.))
                    .flex_shrink_0()
                    .children(pages)
                    .child(date),
            )
        };
        let file = file.when(enabled && !self.unavailable, |d| {
            d.cursor_pointer()
                .on_click(cx.listener(move |s, _, w, cx| s.reopen(path.clone(), w, cx)))
        });
        let remove = row()
            .id(("remove-history", id as u64))
            .role(Role::Button)
            .aria_label("删除这条历史记录")
            .size(p(30.))
            .rounded(p(6.))
            .flex_shrink_0()
            .justify_center()
            .text_color(colors.muted)
            .child(icon("trash", 16.))
            .tooltip(|w, cx| Tooltip::new("删除这条历史记录，保留原 PDF 文件").build(w, cx))
            .when(enabled, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.bg(colors.danger_hover).text_color(colors.danger))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.update_history(HistoryCommand::Remove(id), w, cx)
                    }))
            });
        row()
            .id(("history-row", id as u64))
            .w_full()
            .h(p(if sidebar { 84. } else { 66. }))
            .px(p(if sidebar { 14. } else { 21. }))
            .gap(p(if sidebar { 6. } else { 16. }))
            .border_b_1()
            .border_color(colors.line)
            .hover(move |s| s.bg(colors.hover))
            .child(file.test_support())
            .child(remove.test_support())
    }

    fn history_content(&self, cx: &Context<Self>) -> Div {
        let colors = palette(cx);
        let h = &self.history;
        let body = column().relative().flex_1().min_h_0();
        let Some(latest) = h.entries.first() else {
            let label = if h.busy() {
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
                .text_color(colors.muted)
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
                .border_color(colors.line)
                .cursor_pointer()
                .hover(move |s| s.bg(colors.hover))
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
                .bg(rgb(0xbc393e))
                .text_color(colors.surface)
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
                .px(p(16.))
                .text_center()
                .gap(p(12.))
                .child(
                    div()
                        .text_size(p(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("清空全部 {} 条历史记录？", h.entries.len())),
                )
                .child(
                    div()
                        .text_color(colors.muted)
                        .child("同时清除阅读进度，保留原 PDF 文件。"),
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
        let colors = palette(cx);
        let h = &self.history;
        let sidebar = !h.overlay_open;
        let title = row()
            .gap(p(if sidebar { 8. } else { 10. }))
            .h(p(if sidebar { 52. } else { 60. }))
            .px(p(if sidebar { 14. } else { 21. }))
            .flex_shrink_0()
            .border_b_1()
            .border_color(colors.line)
            .child(
                div()
                    .text_color(colors.accent)
                    .child(icon("file-clock", 21.)),
            )
            .child(
                div()
                    .text_size(p(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("历史记录"),
            )
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_size(p(12.))
                    .text_color(colors.muted)
                    .child(format!("{} 个文件", h.entries.len())),
            )
            .when(!h.confirming && !h.entries.is_empty() && !h.busy(), |d| {
                d.child(
                    row()
                        .id("clear-history")
                        .h(p(30.))
                        .px(p(10.))
                        .rounded(p(5.))
                        .text_size(p(13.))
                        .text_color(colors.danger)
                        .cursor_pointer()
                        .hover(move |s| s.bg(colors.danger_hover))
                        .child("清空记录")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.history.confirming = true;
                            cx.notify();
                        }))
                        .test_support(),
                )
            })
            .when(h.overlay_open, |d| {
                d.child(
                    row()
                        .id("close-history")
                        .size(p(29.))
                        .rounded(p(5.))
                        .justify_center()
                        .cursor_pointer()
                        .hover(move |s| s.bg(colors.hover))
                        .child(icon("close", 17.))
                        .on_click(cx.listener(|s, _, w, cx| s.toggle_history(w, cx))),
                )
            });
        let error = h.error.map(|message| {
            column()
                .id("history-error")
                .role(Role::Label)
                .aria_label(message)
                .aria_value(message)
                .min_h(p(42.))
                .justify_center()
                .px(p(if sidebar { 14. } else { 21. }))
                .py(p(8.))
                .flex_shrink_0()
                .bg(colors.panel)
                .border_t_1()
                .border_color(colors.line)
                .text_size(p(12.))
                .text_color(colors.danger)
                .child(message)
                .test_support()
        });
        let panel = column()
            .overflow_hidden()
            .bg(colors.surface)
            .child(title)
            .child(self.history_content(cx))
            .children(error);
        if sidebar {
            return panel
                .w(relative(0.36))
                .min_w(p(304.))
                .max_w(p(432.))
                .flex_shrink_0()
                .rounded(p(10.))
                .border_1()
                .border_color(colors.line);
        }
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
                    .bg(colors.backdrop)
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_history(w, cx))),
            )
            .child(
                panel
                    .occlude()
                    .size_full()
                    .max_w(p(710.))
                    .max_h(p(498.))
                    .rounded(p(12.))
                    .shadow_lg(),
            )
    }
}
