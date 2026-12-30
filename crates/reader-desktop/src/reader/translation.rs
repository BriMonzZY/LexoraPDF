use super::*;
use controls::Action;
use gpui_kit::component::scroll::ScrollableElement;
use popup::{BODY_PADDING, HEADER_HEIGHT, Handle, TEXT_LEFT, TEXT_RIGHT, line_height};
use reader_app::translation::Input;
use ui::button;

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
            self.open_settings(settings::Page::Translation, true, w, cx);
            return;
        }
        self.auto_translate_pref = enabled;
        self.auto_translate = enabled;
        if !enabled {
            self.dismiss_translation();
        }
        cx.notify();
    }

    pub(super) fn dismiss_translation(&mut self) {
        self.translate_when_ready = false;
        self.translation.dismiss();
        self.popup_placement = popup::Placement::default();
        if matches!(self.gesture, Some(Gesture::DragTranslation(_))) {
            self.gesture = None;
        }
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
        let colors = palette(cx);
        if self.history.overlay_open || !self.auto_translate || !self.selection_ready() {
            return None;
        }
        let state = self.translation.state();
        let ready = matches!(state, TranslationState::Ready(_));
        let text: SharedString = match state {
            TranslationState::Pending(_) => "正在翻译…".into(),
            TranslationState::Ready(text) => text.into(),
            TranslationState::Failed(error) => error.message().into(),
            TranslationState::Closed => return None,
        };
        let r = self.popup_rect(v, &text, w)?;
        let title = Handle::Title
            .element(r, cx)
            .id("translation-title")
            .flex()
            .items_center()
            .flex_1()
            .h_full()
            .gap(p(7.))
            .pl(p(14.))
            .child(icon("languages", 18.).text_color(colors.accent))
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
                    .bg(colors.selected)
                    .text_color(colors.accent)
                    .text_size(p(11.))
                    .child("AI 翻译"),
            )
            .test_support();
        // Buttons are siblings of the drag handle, so pressing them never moves the popup.
        let header = row()
            .gap(p(7.))
            .h(p(HEADER_HEIGHT))
            .flex_shrink_0()
            .pr(p(7.))
            .text_size(p(13.))
            .child(title)
            .when(ready, |d| {
                let (label, glyph, color) = if self.translation_copied {
                    ("已复制", "check", colors.success)
                } else {
                    ("复制译文", "copy", colors.accent)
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
                    .bg(colors.surface)
                    .text_color(color)
                    .h(p(28.))
                    .test_support(),
                )
            })
            .when(matches!(state, TranslationState::Failed(_)), |d| {
                d.child(
                    button(
                        "fix-translation",
                        "设置",
                        "",
                        Action::TranslationSettings,
                        true,
                        cx,
                    )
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
                .bg(colors.surface)
                .text_color(colors.muted)
                .h(p(28.))
                .test_support(),
            );
        let font_size = self.translation_font_size();
        let body = div()
            .pl(p(TEXT_LEFT))
            .pr(p(TEXT_RIGHT))
            .text_size(p(font_size))
            .line_height(p(line_height(font_size)))
            .whitespace_normal()
            .text_color(if ready { colors.ink } else { colors.muted })
            .child(
                div()
                    .id("translation-text")
                    .role(Role::Label)
                    .aria_label(text.clone())
                    // Windows UI Automation reads a static label's name from its value.
                    .aria_value(text.clone())
                    .when(ready, |d| d.cursor_text())
                    .child(if ready {
                        base::SelectableText::new("translation-selection", text).into_any_element()
                    } else {
                        text.into_any_element()
                    })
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
                .bg(colors.surface)
                .border_1()
                .border_color(colors.line)
                .overflow_hidden()
                .occlude()
                .cursor_default()
                // Occlusion shields the PDF, but the window's text selection layer
                // still needs the left press, even when a search field had focus.
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, w, cx| w.focus(&s.focus, cx)),
                )
                .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(header)
                .child(div().h(p(1.)).bg(colors.line).flex_shrink_0())
                // Keep margins outside the scroll content so the last line
                // is reachable and the scrollbar stays clear of resize handles.
                .child(div().flex_1().min_h_0().m(p(BODY_PADDING)).child(body))
                .when(ready, |d| d.children(Self::resize_handles(r, cx)))
                .test_support(),
        )
    }
}
