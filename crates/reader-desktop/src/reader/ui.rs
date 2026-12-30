use super::*;
use controls::Action;
use gpui_kit::{base::A11yDisabledExt, component::tooltip::Tooltip};

const MARK: &[u8] = include_bytes!("../../../../resources/LexoraPDF.svg");
const WELCOME: &[u8] = include_bytes!("../../../../resources/welcome.svg");

fn art(bytes: &[u8]) -> Img {
    img(Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        bytes.to_vec(),
    )))
}

fn title_icon(w: &mut Window, cx: &mut App) -> impl IntoElement {
    // Leave one device pixel around the mark inside its 24 px slot.
    let inset = px(1. / w.scale_factor());
    let side = px(24.) - inset * 2.;
    let pixels = size(side, side).to_device_pixels(w.scale_factor());
    // Rasterize at the display size so the small curves survive fractional scaling.
    let key = ("title-icon", u32::from(pixels.width));
    let raster = w.use_keyed_state(key, cx, |_, cx| {
        let renderer = cx.svg_renderer();
        let svg = renderer.parse_svg(MARK).ok()?;
        renderer
            .render_parsed(&svg, SvgSize::ExactSize(pixels))
            .ok()
    });
    raster
        .read(cx)
        .clone()
        .map_or_else(|| art(MARK), img)
        .id("title-icon")
        .size(side)
        .m(inset)
        .test_support()
}

#[cfg(windows)]
fn window_controls(w: &Window, cx: &App) -> impl IntoElement {
    use gpui_kit::component::{ActiveTheme, IconName};

    let theme = cx.theme();
    let button = |id: &'static str, label: &'static str, area, glyph: IconName| {
        let (hover, pressed, ink) = if area == WindowControlArea::Close {
            (theme.danger, theme.danger_active, theme.danger_foreground)
        } else {
            (
                theme.secondary_hover,
                theme.secondary_active,
                theme.secondary_foreground,
            )
        };
        row()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .w(p(34.))
            .h_full()
            .justify_center()
            .hover(move |s| s.bg(hover).text_color(ink))
            .active(move |s| s.bg(pressed).text_color(ink))
            // Exclude the title bar's drag target from native button hit tests.
            .occlude()
            .window_control_area(area)
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .child(Icon::new(glyph).small())
            .test_support()
    };
    let (id, label, glyph) = if w.is_maximized() {
        ("restore", "还原", IconName::WindowRestore)
    } else {
        ("maximize", "最大化", IconName::WindowMaximize)
    };
    row()
        .id("window-controls")
        .self_start()
        .flex_shrink_0()
        .h(p(32.))
        .child(button(
            "minimize",
            "最小化",
            WindowControlArea::Min,
            IconName::WindowMinimize,
        ))
        .child(button(id, label, WindowControlArea::Max, glyph))
        .child(button(
            "close",
            "关闭",
            WindowControlArea::Close,
            IconName::WindowClose,
        ))
        .test_support()
}

pub(super) fn button(
    id: &'static str,
    title: &'static str,
    glyph: &'static str,
    action: Action,
    enabled: bool,
    cx: &Context<Reader>,
) -> Stateful<Div> {
    let colors = palette(cx);
    let accent =
        matches!(action, Action::Submit | Action::RetryTranslation) || id == "open-primary";
    let tip = match action {
        Action::Open => "打开 PDF  ·  Ctrl + O",
        Action::Print { .. } => "打印  ·  Ctrl + P，按住 Shift 点击可打印当前页",
        Action::History => "历史记录  ·  Ctrl + H",
        Action::Settings => "软件设置  ·  Ctrl + ,",
        Action::TranslationSettings => "翻译设置",
        Action::Find => "搜索文档  ·  Ctrl + F",
        Action::CloseFind => "关闭搜索  ·  Esc",
        Action::MatchCase => "区分大小写",
        Action::WholeWord => "整词匹配",
        Action::FindStep { backwards: true } => "上一个结果  ·  Shift + Enter",
        Action::FindStep { backwards: false } => "下一个结果  ·  Enter",
        Action::Rotate {
            clockwise: true, ..
        } => "顺时针旋转当前页  ·  Ctrl + R，按住 Shift 点击可旋转全部页面",
        Action::Rotate {
            clockwise: false, ..
        } => "逆时针旋转当前页  ·  Ctrl + Shift + R，按住 Shift 点击可旋转全部页面",
        Action::Close => "关闭文档  ·  Ctrl + W",
        Action::Sidebar => "显示或隐藏目录",
        Action::Copy => "复制所选文字  ·  Ctrl + C",
        Action::RetryTranslation => "重试翻译",
        Action::CopyTranslation => "复制译文",
        Action::DismissTranslation => "关闭译文  ·  Esc",
        Action::Previous => "上一页  ·  Page Up",
        Action::Next => "下一页  ·  Page Down",
        Action::ZoomIn => "放大  ·  Ctrl + 加号",
        Action::ZoomOut => "缩小  ·  Ctrl + 减号",
        Action::Actual => "恢复 100%  ·  Ctrl + 0",
        Action::FitWidth => "适合宽度  ·  Ctrl + 2",
        Action::FitHeight => "适应页面高度",
        Action::Submit => "确认密码  ·  Enter",
    };
    button_face(
        div().id(id),
        title,
        glyph,
        accent.then_some(colors.primary),
        enabled,
        &colors,
    )
    .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
    .when(
        matches!(action, Action::MatchCase | Action::WholeWord),
        |d| d.role(Role::Button).aria_label(tip),
    )
    .when(enabled, |d| {
        d.on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
            let action = match action {
                Action::Print { .. } => Action::Print {
                    current: e.modifiers().shift,
                },
                Action::Rotate { clockwise, .. } => Action::Rotate {
                    clockwise,
                    all: e.modifiers().shift,
                },
                other => other,
            };
            s.command(action, w, cx)
        }))
    })
}

fn button_face<T: Styled + ParentElement + StatefulInteractiveElement + FluentBuilder>(
    control: T,
    title: &'static str,
    glyph: &'static str,
    accent: Option<Rgba>,
    enabled: bool,
    colors: &Palette,
) -> T {
    let (hover, pressed) = if accent.is_some() {
        (colors.primary_hover, colors.primary_pressed)
    } else {
        (colors.hover, colors.pressed)
    };
    control
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(p(31.))
        .min_w(p(32.))
        .gap(p(6.))
        .px(p(8.))
        .border_1()
        .border_color(colors.line)
        .bg(colors.panel)
        .rounded(p(6.))
        .when(!glyph.is_empty(), |d| d.child(icon(glyph, 16.)))
        .when(!title.is_empty(), |d| d.child(title))
        .when_some(accent, |d, color| {
            d.bg(color).border_color(color).text_color(rgb(0xffffff))
        })
        .when(!enabled, |d| d.opacity(0.48))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(hover))
                .active(move |s| s.bg(pressed))
        })
}

fn divider(colors: &Palette) -> Div {
    div().w(p(1.)).h(p(18.)).mx(p(3.)).bg(colors.line)
}

impl Reader {
    fn toolbar(&self, cx: &Context<Self>, width: f64) -> Div {
        let colors = palette(cx);
        let wide = width >= 1020.;
        let compact = width < 810. && self.view.is_some();
        let gap = if compact { 2. } else { 6. };
        let tool = |id, title, glyph, action, enabled, cx: &Context<Self>| {
            button(id, title, glyph, action, enabled, cx)
                .when(compact, |d| d.min_w(p(26.)).px(p(4.)))
        };
        let mut bar = row()
            .justify_between()
            .items_start()
            .w_full()
            .px(p(PAD))
            .h(p(TOOLBAR_HEIGHT))
            .flex_shrink_0();
        let open = tool(
            "open",
            "",
            "folder-open",
            Action::Open,
            !self.unavailable,
            cx,
        )
        .role(Role::Button)
        .aria_label("打开 PDF")
        .test_support();
        let can_print = self.view.is_some() && self.printing.available();
        let print = tool(
            "print",
            "",
            "printer",
            Action::Print { current: false },
            can_print,
            cx,
        )
        .role(Role::Button)
        .aria_label("打印")
        .test_support()
        .a11y_disabled(!can_print);
        let active = |d: Stateful<Div>| {
            d.bg(colors.selected)
                .border_color(colors.selected_border)
                .text_color(colors.accent)
        };
        let history = || {
            tool(
                "history",
                if wide || self.view.is_none() {
                    "历史"
                } else {
                    ""
                },
                "file-clock",
                Action::History,
                true,
                cx,
            )
            .when(self.history.overlay_open, active)
            .test_support()
        };
        let settings = tool(
            "settings",
            if self.view.is_none() { "设置" } else { "" },
            "settings",
            Action::Settings,
            true,
            cx,
        )
        .role(Role::Button)
        .aria_label("软件设置")
        .test_support();
        let Some(v) = &self.view else {
            return bar
                .child(
                    row()
                        .gap(p(6.))
                        .child(open)
                        .child(print)
                        .when(self.file.is_some(), |d| d.child(history()))
                        .child(settings),
                )
                .when(self.file.is_some() && !self.unavailable, |d| {
                    d.child(button("close", "关闭", "close", Action::Close, true, cx))
                });
        };
        let zoom = format!("{:.0}%", v.scale(v.current()) * 100.);
        let page = v.current();
        let on_change = cx.listener(Self::set_auto_translate);
        let translate = button_face(
            base::Switch::new("auto-translate"),
            if wide { "划词翻译" } else { "" },
            "languages",
            self.auto_translate.then_some(colors.translate_on),
            true,
            &colors,
        )
        .when(compact, |d| d.min_w(p(26.)).px(p(4.)))
        .accessibility_label("划词翻译")
        .checked(self.auto_translate)
        .focus_visible(|s| s.border_color(rgb(0x5aa3ff)))
        .tooltip(|w, cx| {
            Tooltip::new("划词翻译开启后将新选中的文字发给已配置的 AI 服务，可能消耗额度")
                .build(w, cx)
        })
        .on_change(move |next, _, w, cx| on_change(&next, w, cx));
        let left = row()
            .gap(p(gap))
            .child(open)
            .child(print)
            .child(
                tool("pages", "", "panel-left", Action::Sidebar, true, cx)
                    .role(Role::Button)
                    .aria_label("目录")
                    .when(self.sidebar, active)
                    .test_support(),
            )
            .child(history())
            .when(!compact, |d| d.child(divider(&colors)))
            .child(translate)
            .child(settings);
        let nav = row()
            .gap(p(gap))
            .child(tool(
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
                    .text_color(colors.muted)
                    .mr(p(3.))
                    .child(format!("/  {}", v.count())),
            )
            .child(
                tool(
                    "next",
                    "",
                    "chevron-right",
                    Action::Next,
                    page + 1 < v.count(),
                    cx,
                )
                .test_support(),
            );
        let scale = row()
            .gap(p(gap.min(4.)))
            .child(
                tool(
                    "turn-left",
                    "",
                    "rotate-ccw",
                    Action::Rotate {
                        clockwise: false,
                        all: false,
                    },
                    true,
                    cx,
                )
                .test_support(),
            )
            .child(
                tool(
                    "turn-right",
                    "",
                    "rotate-cw",
                    Action::Rotate {
                        clockwise: true,
                        all: false,
                    },
                    true,
                    cx,
                )
                .test_support(),
            )
            .child(
                tool("find", "", "search", Action::Find, true, cx)
                    .role(Role::Button)
                    .aria_label("搜索文档")
                    .when(self.find.visible, active)
                    .test_support(),
            )
            .when(!compact, |d| d.child(divider(&colors)))
            .child(tool(
                "minus",
                "",
                "minus",
                Action::ZoomOut,
                v.can_zoom_out(page),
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
                    .hover(move |s| s.bg(colors.hover))
                    .child(zoom)
                    .on_click(cx.listener(|s, _, w, cx| s.command(Action::Actual, w, cx))),
            )
            .child(tool(
                "plus",
                "",
                "plus",
                Action::ZoomIn,
                v.can_zoom_in(page),
                cx,
            ))
            .child(
                tool(
                    "fit",
                    if wide { "适合宽度" } else { "" },
                    "maximize",
                    Action::FitWidth,
                    true,
                    cx,
                )
                .when(v.zoom == Zoom::Width, active),
            )
            .when(!compact, |d| d.child(divider(&colors)))
            .child(tool("close", "", "close", Action::Close, true, cx));
        bar = bar.child(left).child(nav).child(scale);
        bar
    }

    fn search_bar(&self, cx: &Context<Self>) -> Div {
        let colors = palette(cx);
        let found = !self.find.matches.is_empty();
        let pages = self.view.as_ref().map_or(0, Layout::count);
        let toggle = |id, glyph, action, selected: bool| {
            button(id, "", glyph, action, true, cx)
                .aria_toggled(selected.into())
                .when(selected, |d| {
                    d.bg(colors.selected)
                        .border_color(colors.accent)
                        .text_color(colors.accent)
                })
                .test_support()
        };
        row()
            .w_full()
            .h(p(FIND_HEIGHT))
            .flex_shrink_0()
            .px(p(PAD))
            .pb(p(9.))
            .gap(p(6.))
            .justify_end()
            .child(
                Input::new(&self.find.input)
                    .w(p(300.))
                    .prefix(icon("search", 16.))
                    .cleanable(true),
            )
            .child(toggle(
                "case",
                "case-sensitive",
                Action::MatchCase,
                self.find.match_case,
            ))
            .child(toggle(
                "whole-word",
                "whole-word",
                Action::WholeWord,
                self.find.whole_word,
            ))
            .child(
                div()
                    .min_w(p(86.))
                    .text_center()
                    .text_color(colors.muted)
                    .text_size(p(13.))
                    .child(self.find.status(pages)),
            )
            .child(button(
                "prev-hit",
                "",
                "chevron-up",
                Action::FindStep { backwards: true },
                found,
                cx,
            ))
            .child(button(
                "next-hit",
                "",
                "chevron-down",
                Action::FindStep { backwards: false },
                found,
                cx,
            ))
            .child(divider(&colors))
            .child(button(
                "close-find",
                "",
                "close",
                Action::CloseFind,
                true,
                cx,
            ))
    }

    fn empty(&self, cx: &Context<Self>) -> Div {
        let colors = palette(cx);
        let body = column()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .gap(p(13.))
            .rounded(p(10.))
            .bg(colors.panel)
            .border_1()
            .border_color(colors.line);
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
                    .text_color(colors.muted)
                    .text_center()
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

    // Keep receiving motion when the pointer leaves a divider or popup handle.
    fn drag_layer(&self, cx: &Context<Self>) -> Option<Div> {
        let cursor = match self.gesture? {
            Gesture::ResizeDirectory { .. } => CursorStyle::ResizeLeftRight,
            Gesture::DragTranslation(drag) => drag.cursor(),
            _ => return None,
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .cursor(cursor)
                .on_mouse_move(cx.listener(Self::motion))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::up)),
        )
    }

    fn status(&self, v: &Layout, wide: bool, colors: &Palette) -> impl IntoElement {
        let i = v.current();
        let page: SharedString = format!("第 {} 页，共 {} 页", i + 1, v.count()).into();
        let bar = row()
            .id("reader-status")
            .role(Role::Status)
            .aria_label(page.clone())
            .w_full()
            .h(p(FOOT))
            .flex_shrink_0()
            .gap(p(10.))
            .px(p(17.))
            .text_size(p(12.))
            .text_color(colors.muted)
            .child(icon("file-text", 14.))
            .child(page)
            .when(wide, |bar| {
                let size = v.size(i);
                let angle = v.rotation(i).degrees();
                bar.child(divider(colors))
                    .child(format!("{:.0} × {:.0} pt", size.w, size.h))
                    .when(angle != 0, |bar| {
                        bar.child(divider(colors)).child(format!("旋转 {angle}°"))
                    })
            });
        let detail = if let Some(msg) = &self.printing.status {
            msg.clone()
        } else if let Some(msg) = &self.problem {
            msg.clone()
        } else if self.progress.as_ref().is_some_and(|p| p.failed) {
            "阅读进度保存失败".into()
        } else if self.copied {
            "已复制到剪贴板".into()
        } else if self.preview.is_some() || !self.selection.text.is_empty() {
            let count = self.preview.as_ref().map_or_else(
                || Some(self.selection.text.chars().count()),
                |preview| preview.characters,
            );
            match count {
                Some(n) => format!("已选择 {n} 个字符"),
                None => "已选择文字".into(),
            }
        } else if self
            .cache
            .get(i, false)
            .is_some_and(|f| f.text.glyphs.is_empty())
        {
            "本页无可提取文字".into()
        } else if self.limited {
            "已限制单页渲染分辨率".into()
        } else {
            return bar.test_support();
        };
        bar.aria_value(detail.clone())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .when(self.copied && self.printing.status.is_none(), |d| {
                        d.text_color(colors.success)
                    })
                    .child(detail),
            )
            .test_support()
    }
}

impl Render for Reader {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = palette(cx);
        self.prepare(w, cx);
        let wide = num(w.viewport_size().width) > 825.;
        let title = TitleBar::new()
            .h(p(TITLE_BAR_HEIGHT))
            .bg(colors.window)
            .border_0()
            .text_color(colors.ink)
            .child(
                row()
                    .flex_shrink_0()
                    .gap(p(10.))
                    .pl(p(4.))
                    .child(title_icon(w, cx))
                    .child(div().font_weight(FontWeight::MEDIUM).child(APP_NAME)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(p(20.))
                    .text_center()
                    .truncate()
                    .text_color(colors.muted)
                    .when_some(self.document_name(), |d, name| d.child(name)),
            );
        #[cfg(windows)]
        let title = title.window_controls(false).child(window_controls(w, cx));
        // Scrolling can move text under a stationary pointer. Also restore
        // the cursor if the document closes during a pan.
        let cursor = self.paper_cursor(w.mouse_position());
        #[cfg(windows)]
        super::canvas::sync_pan_cursor(cursor);
        let body = if let Some(v) = &self.view {
            self.canvas(v, cursor, w, cx)
        } else if self.file.is_none() {
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap(p(PAD))
                .child(self.history_panel(cx))
                .child(self.empty(cx))
        } else {
            self.empty(cx)
        };
        column()
            .id("reader")
            .size_full()
            .track_focus(&self.focus)
            .bg(colors.window)
            .text_color(colors.ink)
            .text_size(p(14.))
            .font_family("Microsoft YaHei UI")
            .on_action(cx.listener(Self::copy_selection))
            .capture_key_down(cx.listener(Self::shortcuts))
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(Self::motion))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                if !s.settings.visible()
                    && let Some(file) = paths.paths().first()
                {
                    s.change_file(Some(file.clone()), None, w, cx);
                }
            }))
            .child(title)
            .child(self.toolbar(cx, num(w.viewport_size().width)))
            .when(self.find.visible, |d| d.child(self.search_bar(cx)))
            .child(
                column()
                    .relative()
                    .px(p(PAD))
                    .when(self.view.is_none(), |d| d.pb(p(PAD)))
                    .flex_1()
                    .min_h_0()
                    .child(body)
                    .when(self.history.overlay_open, |d| {
                        d.child(self.history_panel(cx))
                    }),
            )
            .when_some(self.view.as_ref(), |d, v| {
                d.child(self.status(v, wide, &colors))
            })
            .children(self.drag_layer(cx))
            .children(self.settings_panel(w, cx))
    }
}
