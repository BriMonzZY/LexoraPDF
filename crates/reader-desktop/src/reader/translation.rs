use super::*;
use controls::Action;
use gpui_kit::component::scroll::ScrollableElement;
use reader_app::translation::Input;
use ui::button;

const WIDTH: f64 = 366.;
const LINE_HEIGHT: f64 = 24.;

impl Reader {
    pub(super) fn set_auto_translate(
        &mut self,
        &enabled: &bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        w.focus(&self.focus, cx);
        self.history.hide();
        if enabled && !self.settings.active.ready() {
            self.open_settings(true, w, cx);
            return;
        }
        self.auto_translate = enabled;
        if !enabled {
            self.dismiss_translation();
        }
        cx.notify();
    }

    pub(super) fn dismiss_translation(&mut self) {
        self.translate_when_ready = false;
        self.translation.dismiss();
        self.translation_copied = false;
    }

    fn selection_ready(&self) -> bool {
        self.resolved == self.revision
            && !matches!(self.gesture, Some(Gesture::Selecting { .. }))
            && !self.selection.text.is_empty()
            && !self.selection.boxes.is_empty()
    }

    pub(super) fn translate_selection(&mut self) {
        if !self.auto_translate
            || !self.selection_ready()
            || matches!(self.translation.state(), TranslationState::Pending(_))
        {
            return;
        }
        self.copied = false;
        self.translation_copied = false;
        let input = Input {
            text: self.selection.text.as_str().into(),
            profile: self.settings.active.profile().clone(),
        };
        if let Some(job) = self.translation.begin(self.session, self.revision, input) {
            let id = job.id;
            #[cfg(feature = "ui-test")]
            eprintln!(
                "translation_request={} revision={}",
                id.request, id.revision
            );
            if let Err(error) = self
                .commands
                .translate
                .selection(&job, &self.settings.active)
            {
                // A busy or unavailable queue must not block the window.
                self.translation.finish(id, Err(error));
            }
        } else {
            #[cfg(feature = "ui-test")]
            eprintln!("translation_cache_hit");
        }
    }

    pub(super) fn translation_overlay(
        &self,
        v: &Layout,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if self.history.visible || !self.auto_translate || !self.selection_ready() {
            return None;
        }
        let selection = &self.selection;
        let state = self.translation.state();
        let ready = matches!(state, TranslationState::Ready(_));
        let text: SharedString = match state {
            TranslationState::Pending(_) => "正在翻译…".into(),
            TranslationState::Ready(text) => text.to_string().into(),
            TranslationState::Failed(error) => error.message().into(),
            TranslationState::Closed => return None,
        };
        // Measure with the same font and wrapping width that the body uses.
        // The header stays fixed when a long translation scrolls.
        let width = WIDTH.min(v.width - 28.);
        let mut run = w.text_style().to_run(text.len());
        run.font = font("Microsoft YaHei UI");
        let lines = w
            .text_system()
            .shape_text(text.clone(), p(16.), &[run], Some(p(width - 36.)), Some(5))
            .map(|l| {
                l.iter()
                    .map(|line| 1 + line.wrap_boundaries().len())
                    .sum::<usize>()
            })
            .unwrap_or(2)
            .clamp(1, 5);
        let show_source = v.height >= 350.;
        let chrome = if show_source { 92. } else { 60. };
        let r = v.selection_overlay(selection, width, chrome + lines as f64 * LINE_HEIGHT)?;
        let source: String = selection
            .text
            .chars()
            .take(100)
            .filter(|c| *c != '\r')
            .map(|c| if c == '\n' { ' ' } else { c })
            .collect();
        let header = row()
            .gap(p(7.))
            .h(p(43.))
            .flex_shrink_0()
            .pl(p(14.))
            .pr(p(7.))
            .text_size(p(13.))
            .child(icon("languages", 18.).text_color(rgb(BLUE)))
            .child(
                div().font_weight(FontWeight::SEMIBOLD).child(
                    reader_app::settings::language(&self.settings.active.profile().target)
                        .unwrap_or("译文"),
                ),
            )
            .child(
                div()
                    .rounded(p(5.))
                    .px(p(6.))
                    .py(p(2.))
                    .bg(rgb(0xe9f3ff))
                    .text_color(rgb(0x135fae))
                    .text_size(p(11.))
                    .child("AI 翻译"),
            )
            .child(div().flex_1())
            .when(ready, |d| {
                let (label, glyph, color) = if self.translation_copied {
                    ("已复制", "check", 0x00835c)
                } else {
                    ("复制译文", "copy", BLUE)
                };
                d.child(
                    button(
                        "copy-translation",
                        label,
                        glyph,
                        Action::CopyTranslation,
                        true,
                        cx,
                    )
                    .role(Role::Button)
                    .aria_label(label)
                    .border_0()
                    .bg(rgb(0xffffff))
                    .text_color(rgb(color))
                    .h(p(28.))
                    .test_support(),
                )
            })
            .when(matches!(state, TranslationState::Failed(_)), |d| {
                d.child(
                    button("fix-translation", "设置", "", Action::Settings, true, cx)
                        .test_support(),
                )
                .child(
                    button(
                        "retry-translation",
                        "重试",
                        "",
                        Action::RetryTranslation,
                        true,
                        cx,
                    )
                    .test_support(),
                )
            })
            .child(
                button(
                    "dismiss-translation",
                    "",
                    "close",
                    Action::DismissTranslation,
                    true,
                    cx,
                )
                .role(Role::Button)
                .aria_label("关闭译文")
                .border_0()
                .bg(rgb(0xffffff))
                .text_color(rgb(MUTED))
                .h(p(28.))
                .test_support(),
            );
        let body = div()
            .flex_1()
            .min_h_0()
            .mx(p(15.))
            .pr(p(4.))
            .text_size(p(16.))
            .line_height(p(LINE_HEIGHT))
            .whitespace_normal()
            .text_color(rgb(if ready { INK } else { MUTED }))
            .child(
                div()
                    .id("translation-text")
                    .role(Role::Label)
                    .aria_label(text.clone())
                    // Windows UI Automation reads a static label's name from its value.
                    .aria_value(text.clone())
                    .child(text)
                    .test_support(),
            )
            .overflow_y_scrollbar()
            .id(("translation-scroll", self.revision));
        Some(
            column()
                .id("translation-popup")
                .role(Role::Dialog)
                .aria_label("AI 翻译")
                .absolute()
                .left(p(r.x))
                .top(p(r.y))
                .w(p(r.w))
                .h(p(r.h))
                .rounded(p(12.))
                .shadow_lg()
                .bg(rgb(0xffffff))
                .border_1()
                .border_color(rgb(0xbecfe2))
                .overflow_hidden()
                .occlude()
                .cursor_default()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(header)
                .child(div().h(p(1.)).bg(rgb(0xe3ebf4)).flex_shrink_0())
                .when(show_source, |d| {
                    d.child(
                        div()
                            .mx(p(15.))
                            .mt(p(8.))
                            .mb(p(4.))
                            .h(p(20.))
                            .flex_shrink_0()
                            .text_size(p(13.))
                            .text_color(rgb(MUTED))
                            .truncate()
                            .child(source),
                    )
                })
                .child(body)
                .pb(p(12.))
                .test_support(),
        )
    }
}
