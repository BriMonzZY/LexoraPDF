use super::*;
use controls::Action;
use gpui_kit::component::tooltip::Tooltip;

const MARK: &[u8] = include_bytes!("../../../../resources/pdf-reader.svg");
const WELCOME: &[u8] = include_bytes!("../../../../resources/welcome.svg");

fn art(bytes: &[u8]) -> Img {
    img(Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        bytes.to_vec(),
    )))
}

fn button(
    id: &'static str,
    title: &'static str,
    glyph: &'static str,
    action: Action,
    enabled: bool,
    cx: &Context<Reader>,
) -> Stateful<Div> {
    let accent = matches!(action, Action::Submit) || id == "open-primary";
    let tip = match action {
        Action::Open => "打开 PDF  ·  Ctrl + O",
        Action::History => "历史记录  ·  Ctrl + H",
        Action::Close => "关闭文档  ·  Ctrl + W",
        Action::Sidebar => "显示或隐藏目录",
        Action::Copy => "复制所选文字  ·  Ctrl + C",
        Action::Previous => "上一页  ·  Page Up",
        Action::Next => "下一页  ·  Page Down",
        Action::Zoom(f) if f > 1. => "放大  ·  Ctrl + 加号",
        Action::Zoom(_) => "缩小  ·  Ctrl + 减号",
        Action::Actual => "恢复 100%  ·  Ctrl + 0",
        Action::Fit => "适合宽度  ·  Ctrl + 2",
        Action::Submit => "确认密码  ·  Enter",
    };
    row()
        .id(id)
        .justify_center()
        .h(p(31.))
        .min_w(p(32.))
        .gap(p(6.))
        .px(p(8.))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(PAPER))
        .rounded(p(6.))
        .when(!glyph.is_empty(), |d| d.child(icon(glyph, 16.)))
        .when(!title.is_empty(), |d| d.child(title))
        .when(accent, |d| {
            d.bg(rgb(BLUE))
                .border_color(rgb(BLUE))
                .text_color(rgb(0xffffff))
        })
        .when(!enabled, |d| d.opacity(0.48))
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(rgb(if accent { 0x075ab2 } else { 0xe2edfa })))
                .active(move |s| s.bg(rgb(if accent { 0x06478b } else { 0xd2e6fd })))
                .on_click(cx.listener(move |s, _, w, cx| s.command(action, w, cx)))
        })
}

fn divider() -> Div {
    div().w(p(1.)).h(p(18.)).mx(p(3.)).bg(rgb(LINE))
}

impl Reader {
    fn toolbar(&self, cx: &Context<Self>, wide: bool) -> Div {
        let mut bar = row()
            .justify_between()
            .w_full()
            .px(p(PAD))
            .h(p(TOP - 34.))
            .flex_shrink_0();
        let open = button(
            "open",
            "打开",
            "folder-open",
            Action::Open,
            !self.unavailable,
            cx,
        );
        let history = button(
            "history",
            if wide || self.view.is_none() {
                "历史记录"
            } else {
                ""
            },
            "file-clock",
            Action::History,
            true,
            cx,
        )
        .when(self.history.visible, |d| {
            d.bg(rgb(0xe0efff))
                .border_color(rgb(0xb6d5f9))
                .text_color(rgb(BLUE))
        });
        let Some(v) = &self.view else {
            return bar
                .child(row().gap(p(6.)).child(open).child(history))
                .when(self.file.is_some() && !self.unavailable, |d| {
                    d.child(button("close", "关闭", "close", Action::Close, true, cx))
                });
        };
        let zoom = format!("{:.0}%", v.scale(v.current()) * 100.);
        let page = v.current();
        let active = |d: Stateful<Div>| {
            d.bg(rgb(0xe0efff))
                .border_color(rgb(0xb6d5f9))
                .text_color(rgb(BLUE))
        };
        let left = row()
            .gap(p(6.))
            .child(open)
            .child(
                button("pages", "目录", "panel-left", Action::Sidebar, true, cx)
                    .when(self.sidebar, active),
            )
            .child(button(
                "copy",
                if wide { "复制" } else { "" },
                "copy",
                Action::Copy,
                !self.selection.text.is_empty(),
                cx,
            ))
            .child(history);
        let nav = row()
            .gap(p(6.))
            .child(button(
                "prev",
                "",
                "chevron-left",
                Action::Previous,
                page > 0,
                cx,
            ))
            .child(
                Input::new(&self.page_input)
                    .small()
                    .w(p(if v.count() > 999 { 72. } else { 52. })),
            )
            .child(
                div()
                    .text_color(rgb(MUTED))
                    .mr(p(3.))
                    .child(format!("/  {}", v.count())),
            )
            .child(button(
                "next",
                "",
                "chevron-right",
                Action::Next,
                page + 1 < v.count(),
                cx,
            ));
        let scale = row()
            .gap(p(4.))
            .child(button(
                "minus",
                "",
                "minus",
                Action::Zoom(1. / 1.2),
                v.scale(page) > 0.201,
                cx,
            ))
            .child(
                row()
                    .id("zoom")
                    .w(p(52.))
                    .h(p(31.))
                    .rounded(p(5.))
                    .justify_center()
                    .cursor_pointer()
                    .tooltip(|w, cx| Tooltip::new("恢复 100%  ·  Ctrl + 0").build(w, cx))
                    .hover(|s| s.bg(rgb(0xdfebf7)))
                    .child(zoom)
                    .on_click(cx.listener(|s, _, w, cx| s.command(Action::Actual, w, cx))),
            )
            .child(button(
                "plus",
                "",
                "plus",
                Action::Zoom(1.2),
                v.scale(page) < 5.999,
                cx,
            ))
            .child(
                button(
                    "fit",
                    if wide { "适合宽度" } else { "" },
                    "maximize",
                    Action::Fit,
                    true,
                    cx,
                )
                .when(v.zoom == Zoom::Width, active),
            )
            .child(divider())
            .child(button("close", "", "close", Action::Close, true, cx));
        bar = bar.child(left).child(nav).child(scale);
        bar
    }

    fn empty(&self, cx: &Context<Self>) -> Div {
        let body = column()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(p(13.))
            .rounded(p(10.))
            .bg(rgb(PAPER))
            .border_1()
            .border_color(rgb(LINE));
        if self.locked {
            return body
                .child(icon("file-text", 34.))
                .child(
                    div().text_size(p(19.)).child(
                        self.problem
                            .clone()
                            .unwrap_or_else(|| "此 PDF 需要密码".into()),
                    ),
                )
                .child(Input::new(&self.password).w(p(270.)).mask_toggle())
                .child(button("unlock", "打开文档", "", Action::Submit, true, cx));
        }
        if let Some(msg) = &self.problem {
            return body
                .child(icon("circle-alert", 34.))
                .child(msg.clone())
                .when(!self.unavailable, |d| {
                    d.child(button(
                        "open-primary",
                        "选择其他文件",
                        "folder-open",
                        Action::Open,
                        true,
                        cx,
                    ))
                });
        }
        if self.file.is_some() {
            return body.child("正在打开文档…");
        }
        body.child(art(WELCOME).w(p(192.)).h(p(130.)))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(p(21.))
                    .child("打开 PDF 文档"),
            )
            .child(
                div()
                    .text_size(p(14.))
                    .text_color(rgb(MUTED))
                    .child("将文件拖到此处，或按 Ctrl + O 选择本地文件"),
            )
            .child(
                button(
                    "open-primary",
                    "选择文件",
                    "folder-open",
                    Action::Open,
                    true,
                    cx,
                )
                .mt(p(10.))
                .h(p(37.))
                .px(p(22.)),
            )
            .child(div().h(p(25.)))
    }

    fn status(&self, wide: bool) -> Div {
        let mut status = row()
            .w_full()
            .h(p(FOOT))
            .flex_shrink_0()
            .justify_between()
            .px(p(17.))
            .text_size(p(12.))
            .text_color(rgb(MUTED));
        if let Some(v) = &self.view {
            let i = v.current();
            let size = v.size(i);
            let detail = if let Some(msg) = &self.problem {
                msg.clone()
            } else if self.copied {
                "已复制到剪贴板".into()
            } else if !self.selection.text.is_empty() {
                format!(
                    "已选择 {} 个字符    Ctrl + C 复制",
                    self.selection.text.chars().count()
                )
            } else if self.cache.get(i, false).is_some_and(|f| !f.has_text) {
                "本页无可提取文字".into()
            } else if self.limited {
                "已限制单页渲染分辨率".into()
            } else if wide {
                "Ctrl + 滚轮缩放     ·     拖动选择文字".into()
            } else {
                String::new()
            };
            status = status
                .child(
                    row()
                        .gap(p(10.))
                        .child(icon("file-text", 14.))
                        .child(format!("第 {} 页，共 {} 页", i + 1, v.count()))
                        .when(wide, |d| {
                            d.child(divider())
                                .child(format!("{:.0} × {:.0} pt", size.w, size.h))
                        }),
                )
                .child(
                    div()
                        .text_color(rgb(if self.copied { 0x00835c } else { MUTED }))
                        .child(detail),
                );
        } else {
            status = status.child(
                row()
                    .gap(p(6.))
                    .child(icon("book-open", 14.))
                    .child("本地阅读"),
            );
        }
        status.child(
            row()
                .gap(p(6.))
                .child(
                    div()
                        .size(p(6.))
                        .rounded_full()
                        .bg(rgb(if self.unavailable { 0xdf7251 } else { 0x169379 })),
                )
                .child("只读"),
        )
    }
}

impl Render for Reader {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.prepare(w, cx);
        let wide = num(w.viewport_size().width) > 825.;
        let title = TitleBar::new()
            .bg(rgb(0xeff5fa))
            .border_color(rgb(0xeff5fa))
            .text_color(rgb(INK))
            .child(
                row()
                    .gap(p(8.))
                    .pl(p(6.))
                    .child(art(MARK).size(p(21.)))
                    .child(div().font_weight(FontWeight::MEDIUM).child("PDF 阅读器")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(p(20.))
                    .text_center()
                    .truncate()
                    .text_color(rgb(MUTED))
                    .when(self.file.is_some(), |d| d.child(self.title())),
            );
        let body = if let Some(v) = &self.view {
            self.canvas(v, cx)
        } else {
            self.empty(cx)
        };
        column()
            .id("reader")
            .size_full()
            .track_focus(&self.focus)
            .bg(rgb(0xeff5fa))
            .text_color(rgb(INK))
            .text_size(p(14.))
            .font_family("Microsoft YaHei UI")
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(Self::motion))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                if let Some(file) = paths.paths().first() {
                    s.change_file(Some(file.clone()), None, w, cx);
                }
            }))
            .child(title)
            .child(self.toolbar(cx, wide))
            .child(
                column()
                    .relative()
                    .px(p(PAD))
                    .flex_1()
                    .min_h_0()
                    .child(body)
                    .when(self.history.visible, |d| d.child(self.history_panel(cx))),
            )
            .child(self.status(wide))
    }
}
