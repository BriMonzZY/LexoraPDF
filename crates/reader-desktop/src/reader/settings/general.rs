use super::*;
use gpui_kit::base::A11yDisabledExt;
use reader_ai::updates;

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
enum Update {
    #[default]
    Idle,
    Checking,
    Current,
    Available(String),
    Failed(&'static str),
}

#[derive(Default)]
pub(super) struct General {
    theme: ThemePreference,
    theme_error: Option<&'static str>,
    save: Option<Task<()>>,
    update: Update,
}

impl General {
    pub(super) fn new(
        initial: Result<ThemePreference>,
        w: &mut Window,
        cx: &mut Context<Reader>,
    ) -> Self {
        let theme_error = initial.is_err().then_some("无法读取主题，暂时跟随系统。");
        let theme = initial.unwrap_or_default();
        theme::apply(theme, w, cx);
        cx.observe_window_appearance(w, |s, w, cx| {
            theme::apply(s.settings.general.theme, w, cx);
        })
        .detach();
        Self {
            theme,
            theme_error,
            ..Self::default()
        }
    }
}

impl Reader {
    fn select_theme(&mut self, value: ThemePreference, w: &mut Window, cx: &mut Context<Self>) {
        let general = &mut self.settings.general;
        if general.theme == value && general.theme_error.is_none() {
            return;
        }
        general.theme = value;
        general.theme_error = None;
        theme::apply(value, w, cx);
        cx.notify();
        // Writes are FIFO. Only the most recent selection should report a save failure.
        let reply = self.settings.store.save_theme(value);
        general.save = Some(cx.spawn_in(w, async move |weak, cx| {
            if reply.await.is_err() {
                let _ = weak.update_in(cx, |s, _, cx| {
                    s.settings.general.theme_error =
                        Some("主题仅在本次运行中生效，点击选项可重试保存。");
                    cx.notify();
                });
            }
        }));
    }

    fn check_updates(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.settings.general.update, Update::Checking) {
            return;
        }
        self.settings.general.update = Update::Checking;
        cx.notify();
        let reply = self.commands.background.spawn(updates::check(VERSION));
        cx.spawn_in(w, async move |weak, cx| {
            let update = match reply.await {
                Ok(Ok(Some(version))) => Update::Available(version),
                Ok(Ok(None)) => Update::Current,
                Ok(Err(message)) => Update::Failed(message),
                Err(_) => Update::Failed("检查更新失败，请稍后重试。"),
            };
            let _ = weak.update_in(cx, |s, _, cx| {
                s.settings.general.update = update;
                cx.notify();
            });
        })
        .detach();
    }

    fn theme_picker(&self, compact: bool, small: bool, cx: &Context<Self>) -> Stateful<Div> {
        let colors = palette(cx);
        let choice = |theme, id: &'static str, glyph, name: &'static str| {
            let selected = self.settings.general.theme == theme;
            column()
                .id(id)
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(if selected {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .flex_1()
                .min_w_0()
                .p(p(4.))
                .rounded(p(10.))
                .border_2()
                .border_color(if selected { colors.accent } else { colors.line })
                .bg(if selected {
                    colors.selected
                } else {
                    colors.surface
                })
                .when(selected, |d| {
                    d.text_color(colors.accent).font_weight(FontWeight::MEDIUM)
                })
                .when(!selected, |d| {
                    d.hover(move |s| s.bg(colors.hover).border_color(colors.selected_border))
                })
                .cursor_pointer()
                .on_click(cx.listener(move |s, _, w, cx| s.select_theme(theme, w, cx)))
                .child(preview(
                    theme,
                    if small {
                        54.
                    } else if compact {
                        83.
                    } else {
                        112.
                    },
                ))
                .child(
                    row()
                        .h(p(if small { 30. } else { 40. }))
                        .pt(p(4.))
                        .px(p(if small { 4. } else { 8. }))
                        .gap(p(6.))
                        .child(icon(glyph, 16.))
                        .child(name)
                        .child(div().flex_1())
                        .when(selected, |d| d.child(icon("check", 16.))),
                )
                .test_support()
        };
        row()
            .id("theme-picker")
            .role(Role::RadioGroup)
            .aria_label("主题")
            .gap(p(if small { 8. } else { 12. }))
            .child(choice(
                ThemePreference::System,
                "theme-system",
                "monitor",
                "跟随系统",
            ))
            .child(choice(ThemePreference::Light, "theme-light", "sun", "浅色"))
            .child(choice(ThemePreference::Dark, "theme-dark", "moon", "深色"))
    }

    fn update_row(&self, small: bool, cx: &Context<Self>) -> Div {
        let colors = palette(cx);
        let update = &self.settings.general.update;
        let checking = matches!(update, Update::Checking);
        let (message, color) = match update {
            Update::Idle => ("通过 GitHub 检查最新正式版".into(), colors.muted),
            Update::Checking => ("正在检查更新…".into(), colors.muted),
            Update::Current => ("已是最新版本".into(), colors.success),
            Update::Available(version) => (format!("发现新版本 v{version}"), colors.success),
            Update::Failed(message) => (message.to_string(), colors.danger),
        };
        let check = row()
            .id("check-updates")
            .role(Role::Button)
            .aria_label("检查更新")
            .h(p(34.))
            .gap(p(7.))
            .px(p(14.))
            .rounded(p(6.))
            .text_color(rgb(0xffffff))
            .bg(colors.primary)
            .child(icon("refresh-cw", 15.))
            .child(if checking {
                "检查中…"
            } else {
                "检查更新"
            })
            .when(checking, |d| d.opacity(0.6))
            .when(!checking, |d| {
                d.cursor_pointer()
                    .hover(move |s| s.bg(colors.primary_hover))
                    .on_click(cx.listener(|s, _, w, cx| s.check_updates(w, cx)))
            })
            .test_support()
            .a11y_disabled(checking);
        row()
            .gap(p(10.))
            .p(p(if small { 12. } else { 18. }))
            .rounded(p(9.))
            .border_1()
            .border_color(colors.line)
            .bg(colors.panel)
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap(p(4.))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("当前版本  v{VERSION}")),
                    )
                    .child(
                        div()
                            .id("update-status")
                            .role(Role::Label)
                            .aria_label(message.clone())
                            .aria_value(message.clone())
                            .text_color(color)
                            .text_size(p(13.))
                            .child(message)
                            .test_support(),
                    ),
            )
            .when(matches!(update, Update::Available(_)), |d| {
                d.child(
                    row()
                        .id("open-release")
                        .role(Role::Button)
                        .aria_label("前往下载")
                        .h(p(34.))
                        .gap(p(4.))
                        .px(p(6.))
                        .rounded(p(6.))
                        .text_color(colors.accent)
                        .cursor_pointer()
                        .hover(move |s| s.bg(colors.hover))
                        .child("前往下载")
                        .child(icon("arrow-up-right", 15.))
                        .on_click(|_, _, cx| cx.open_url(updates::RELEASE_PAGE))
                        .test_support(),
                )
            })
            .child(check)
    }

    pub(super) fn general_settings(&self, compact: bool, small: bool, cx: &Context<Self>) -> Div {
        let colors = palette(cx);
        let spacing = if small {
            12.
        } else if compact {
            18.
        } else {
            26.
        };
        let heading = |name: &'static str| {
            div()
                .text_size(p(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(name)
        };
        let body = column()
            .px(p(if small { 16. } else { 24. }))
            .py(p(spacing))
            .child(heading("主题"))
            .child(
                div()
                    .mt(p(4.))
                    .mb(p(spacing * 0.65))
                    .text_color(colors.muted)
                    .text_size(p(13.))
                    .child("切换后立即生效，PDF 页面保持原色。"),
            )
            .child(self.theme_picker(compact, small, cx))
            .when_some(self.settings.general.theme_error, |d, message| {
                d.child(
                    div()
                        .mt(p(6.))
                        .text_size(p(13.))
                        .text_color(colors.danger)
                        .child(message),
                )
            })
            .child(div().my(p(spacing)).h(p(1.)).bg(colors.line))
            .child(heading("更新").mb(p(spacing * 0.6)))
            .child(self.update_row(small, cx));
        column().flex_1().min_h_0().child(
            div()
                .flex_1()
                .min_h_0()
                .child(body)
                .overflow_y_scrollbar()
                .id("general-settings-scroll"),
        )
    }
}

/// The three previews deliberately retain their own colours in both UI modes.
fn preview(theme: ThemePreference, height: f64) -> Div {
    let fill = |light, dark| -> Background {
        match theme {
            ThemePreference::Light => rgb(light).into(),
            ThemePreference::Dark => rgb(dark).into(),
            ThemePreference::System => linear_gradient(
                90.,
                linear_color_stop(rgb(light), 0.499),
                linear_color_stop(rgb(dark), 0.501),
            ),
        }
    };
    let bar = |width, color| {
        div()
            .w(relative(width))
            .h(p(3.))
            .rounded_full()
            .bg(rgb(color))
    };
    let sheet = column()
        .w(relative(0.62))
        .h(relative(0.82))
        .p(p(height * 0.08))
        .gap(p(height * 0.055))
        .rounded(p(2.))
        .bg(rgb(0xffffff))
        .shadow_sm()
        .child(bar(0.55, 0x458edd))
        .child(bar(1., 0xc1cfdf))
        .child(bar(0.8, 0xc1cfdf));
    column()
        .h(p(height))
        .rounded(p(6.))
        .overflow_hidden()
        .bg(fill(0xdde8f3, 0x111922))
        .child(
            row()
                .h(p(height * 0.21))
                .rounded_t(p(6.))
                .px(p(7.))
                .gap(p(4.))
                .bg(fill(0xc3d6ea, 0x394c63))
                .children(
                    [0x2876cd, 0x829fbc, 0x829fbc]
                        .map(|c| div().size(p(4.)).rounded_full().bg(rgb(c))),
                ),
        )
        .child(
            row()
                .flex_1()
                .child(
                    column()
                        .w(relative(0.22))
                        .rounded_bl(p(6.))
                        .h_full()
                        .p(p(5.))
                        .gap(p(4.))
                        .bg(rgb(if theme == ThemePreference::Dark {
                            0x263444
                        } else {
                            0xf2f7fc
                        }))
                        .child(bar(1., 0x458edd))
                        .child(bar(0.75, 0x99b1cd)),
                )
                .child(row().flex_1().h_full().justify_center().child(sheet)),
        )
}
