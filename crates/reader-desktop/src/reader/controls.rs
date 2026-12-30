use super::*;

fn copy_text(text: &str, cx: &App) {
    let item = ClipboardItem::new_string(text.to_owned());
    #[cfg(feature = "ui-test")]
    if std::env::var_os("LEXORA_TEST_CLIPBOARD").is_some() {
        // Never overwrite the user's clipboard in automated window tests.
        eprintln!("clipboard_chars={}", item.text().unwrap().chars().count());
        return;
    }
    cx.write_to_clipboard(item);
}

#[derive(Clone, Copy)]
pub(super) enum Action {
    Open,
    Print { current: bool },
    History,
    Settings,
    TranslationSettings,
    Find,
    CloseFind,
    MatchCase,
    WholeWord,
    FindStep { backwards: bool },
    Rotate { clockwise: bool, all: bool },
    Close,
    Sidebar,
    Copy,
    RetryTranslation,
    CopyTranslation,
    DismissTranslation,
    Previous,
    Next,
    ZoomIn,
    ZoomOut,
    Actual,
    FitWidth,
    FitHeight,
    Submit,
}

impl Reader {
    pub(super) fn reset_selection(&mut self) {
        self.gesture = None;
        self.preview = None;
        self.selection = Selection::default();
        self.copied = false;
        self.selection_request = None;
        self.dismiss_translation();
        self.copy_when_ready = false;
        self.revision += 1;
    }

    fn request_selection(&mut self, request: SelectionRequest) {
        // Once snapped, the PDF index completely determines the endpoint.
        // Keep the actual coordinates for PDFium's unsnapped margin fallback.
        if let (
            Some(SelectionRequest::Drag { anchor: a, head: b }),
            SelectionRequest::Drag { anchor, head },
        ) = (self.selection_request, request)
            && a == anchor
            && b.spec.page == head.spec.page
            && head.character.is_some()
            && b.character == head.character
        {
            return;
        }
        if self.selection_request == Some(request) {
            return;
        }
        self.selection_request = Some(request);
        self.preview = None;
        self.revision += 1;
        self.copy_when_ready = false;
        self.copied = false;
        self.dismiss_translation();
        #[cfg(feature = "ui-test")]
        {
            self.selection_started = Instant::now();
            if std::env::var_os("LEXORA_TEST_SELECTION").is_some() {
                eprintln!("selection_input={}", self.revision);
            }
        }
    }

    fn choose(&self, w: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("打开 PDF".into()),
        });
        cx.spawn_in(w, async move |weak, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = weak.update_in(cx, |s, w, cx| s.change_file(Some(path), None, w, cx));
            }
        })
        .detach();
    }

    pub(super) fn selection_pending(&self) -> bool {
        self.selection_request.is_some() && self.resolved != self.revision
    }

    // GPUI dispatches its Copy action before raw key events. Keep both kinds
    // of selection on the reader's clipboard path and leave inputs alone.
    pub(super) fn copy_selection(
        &mut self,
        _: &base::input::Copy,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.focus.is_focused(w) && !self.settings.visible() && !self.history.overlay_open {
            self.command(Action::Copy, w, cx);
        } else {
            cx.propagate();
        }
    }

    pub(super) fn command(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        self.command_at(action, None, w, cx);
    }

    pub(super) fn command_at(
        &mut self,
        action: Action,
        anchor: Option<(f64, f64)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use self::Action::*;
        w.focus(&self.focus, cx);
        if !matches!(action, History) {
            self.history.hide();
        }
        match action {
            Open => self.choose(w, cx),
            Print { current } => self.print_document(current, w, cx),
            History => self.toggle_history(w, cx),
            Settings => self.open_settings(settings::Page::General, false, w, cx),
            TranslationSettings => self.open_settings(settings::Page::Translation, false, w, cx),
            Find => self.find.show(w, cx),
            CloseFind => self.find.close(w, cx),
            MatchCase | WholeWord => {
                let option = if matches!(action, MatchCase) {
                    &mut self.find.match_case
                } else {
                    &mut self.find.whole_word
                };
                *option = !*option;
                self.find.start(w, cx);
                self.find.input.update(cx, |input, cx| input.focus(w, cx));
            }
            FindStep { backwards } => {
                if let Some(v) = &mut self.view {
                    self.find.step(backwards, v);
                    self.find.input.update(cx, |input, cx| input.focus(w, cx));
                }
            }
            Close => self.change_file(None, None, w, cx),
            Submit => self.unlock(w, cx),
            Sidebar => self.sidebar = !self.sidebar,
            Copy => {
                // Copy can arrive before PDFium returns the final mouse-up range.
                self.copy_when_ready = self.selection_pending();
                let translated = base::TextSelection::selected_text(w, cx);
                let text = if translated.is_empty() {
                    &self.selection.text
                } else {
                    &translated
                };
                if !self.copy_when_ready && !text.is_empty() {
                    copy_text(text, cx);
                    self.copied = true;
                    self.translation_copied = false;
                }
            }
            RetryTranslation => self.translate_selection(),
            CopyTranslation => {
                if let TranslationState::Ready(text) = self.translation.state() {
                    copy_text(text, cx);
                    self.copied = false;
                    self.translation_copied = true;
                }
            }
            DismissTranslation => self.dismiss_translation(),
            _ => {
                if let Some(v) = &mut self.view {
                    let (x, y) = anchor.unwrap_or((v.width * 0.5, v.height * 0.5));
                    match action {
                        Previous => v.jump(v.current().saturating_sub(1)),
                        Next => v.jump(v.current() + 1),
                        Rotate { clockwise, all } => {
                            self.gesture = None;
                            self.settle = None;
                            v.rotate(clockwise, all);
                            #[cfg(feature = "ui-test")]
                            eprintln!(
                                "rotation={:?} page={} all={all}",
                                v.rotation(v.current()),
                                v.current() + 1
                            );
                        }
                        ZoomIn => v.zoom_by(1.2, x, y),
                        ZoomOut => v.zoom_by(1. / 1.2, x, y),
                        Actual => v.zoom_at(Zoom::Scale(1.), x, y),
                        FitWidth => v.zoom_at(Zoom::Width, x, y),
                        FitHeight => v.zoom_at(Zoom::Height, x, y),
                        _ => {}
                    }
                }
            }
        }
        cx.notify();
    }

    // These document shortcuts also work when an input owns the keyboard.
    pub(super) fn shortcuts(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use self::Action::*;
        let k = &event.keystroke;
        if self.settings.visible() {
            if k.key == "escape" {
                self.close_settings(w, cx);
                cx.stop_propagation();
            }
            return;
        }
        if k.modifiers.control && k.key == "," {
            self.command(Settings, w, cx);
            cx.stop_propagation();
            return;
        }
        if self.view.is_none() || self.history.overlay_open {
            return;
        }
        let action = match k.key.as_str() {
            "p" if k.modifiers.control && !k.modifiers.alt => Print {
                current: k.modifiers.shift,
            },
            "escape" if self.printing.busy => {
                self.printing.cancel();
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "f" if k.modifiers.control => Find,
            "r" if k.modifiers.control => Rotate {
                clockwise: !k.modifiers.shift,
                all: false,
            },
            "f3" if self.find.visible => FindStep {
                backwards: k.modifiers.shift,
            },
            "f3" => Find,
            "escape" if !matches!(self.translation.state(), TranslationState::Closed) => {
                DismissTranslation
            }
            "escape" if self.find.visible => CloseFind,
            "w" if k.modifiers.control => Close,
            "o" if k.modifiers.control => Open,
            _ => return,
        };
        self.command(action, w, cx);
        cx.stop_propagation();
    }

    pub(super) fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        if self.settings.visible() {
            return;
        }
        use self::Action::*;
        let k = &event.keystroke;
        let key = k.key.as_str();
        if k.modifiers.control && key == "h" {
            self.command(History, w, cx);
            cx.stop_propagation();
            return;
        }
        if self.history.overlay_open || self.history.confirming {
            match key {
                "escape" if self.history.confirming => self.history.confirming = false,
                "escape" => self.history.hide(),
                "o" if k.modifiers.control => self.command(Open, w, cx),
                _ => return,
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if key == "escape" {
            if self.locked {
                self.change_file(None, None, w, cx);
            }
            self.reset_selection();
            w.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        if !self.focus.is_focused(w) {
            return;
        }
        let action = if k.modifiers.control {
            match key {
                "o" => Open,
                "w" => Close,
                "+" | "=" | "add" => ZoomIn,
                "-" | "subtract" => ZoomOut,
                "0" => Actual,
                "2" => FitWidth,
                "g" if self.view.is_some() => {
                    self.page_input.update(cx, |input, cx| {
                        input.focus(w, cx);
                        input.select_all(w, cx);
                    });
                    return;
                }
                _ => return,
            }
        } else {
            let Some(v) = &mut self.view else { return };
            match key {
                "enter" if self.find.visible => FindStep {
                    backwards: k.modifiers.shift,
                },
                "pageup" | "left" => Previous,
                "pagedown" | "right" => Next,
                "up" | "down" | "home" | "end" | "space" => {
                    let y = match key {
                        "up" => v.y - 48.,
                        "down" => v.y + 48.,
                        "home" => 0.,
                        "end" => v.max_y(),
                        _ => v.y + v.height * if k.modifiers.shift { -0.88 } else { 0.88 },
                    };
                    v.scroll_to(v.x, y);
                    cx.notify();
                    return;
                }
                _ => return,
            }
        };
        self.command(action, w, cx);
        cx.stop_propagation();
    }

    pub(super) fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let x = num(event.position.x) - self.left();
        let y = num(event.position.y) - self.top();
        let Some(v) = &mut self.view else { return };
        let delta = event.delta.pixel_delta(px(30.));
        let (dx, dy) = (num(delta.x), num(delta.y));
        if x < 0. && self.sidebar {
            *self.directory.scroll_mut() -= dy;
        } else if event.modifiers.control {
            let f = (dy * 0.002).clamp(-0.7, 0.7).exp();
            v.zoom_by(f, x, y);
        } else if event.modifiers.shift && dx == 0. {
            v.scroll_to(v.x - dy, v.y);
        } else {
            v.scroll_to(v.x - dx, v.y - dy);
        }
        cx.notify();
    }

    pub(super) fn scroll_target(&self, v: &Layout, x: f64, y: f64) -> Option<ScrollTarget> {
        if self.sidebar && x < 0. {
            (y >= HEADER && x >= -BAR_HIT).then_some(ScrollTarget::Directory)
        } else if x >= v.width - BAR_HIT && v.max_y() > 0. {
            Some(ScrollTarget::Vertical)
        } else if y >= v.height - BAR_HIT && v.max_x() > 0. {
            Some(ScrollTarget::Horizontal)
        } else {
            None
        }
    }

    fn text_hit(&self, hit: Hit) -> Option<Hit> {
        let frame = self.sharp_page_frame(self.view.as_ref()?, hit.spec.page)?;
        frame.text.snap(hit)
    }

    pub(super) fn paper_cursor(&self, point: Point<Pixels>) -> CursorStyle {
        match self.gesture {
            Some(Gesture::Selecting { .. }) => return CursorStyle::IBeam,
            Some(Gesture::Pan(_)) => return CursorStyle::ClosedHand,
            Some(_) => return CursorStyle::Arrow,
            None => {}
        }
        let x = num(point.x) - self.left();
        let y = num(point.y) - self.top();
        if let Some(v) = &self.view
            && self.scroll_target(v, x, y).is_none()
            && let Some(hit) = v.hit(x, y, self.dpi, false)
            && self.text_hit(hit).is_some()
        {
            CursorStyle::IBeam
        } else {
            CursorStyle::Arrow
        }
    }

    pub(super) fn down(&mut self, event: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus, cx);
        let x = num(event.position.x) - self.left();
        let y = num(event.position.y) - self.top();
        let Some(v) = &self.view else { return };
        if event.button == MouseButton::Middle {
            self.gesture = Some(Gesture::Pan(event.position));
        } else if let Some(target) = self.scroll_target(v, x, y)
            && let Some(bar) = target.bar(v, &self.directory)
        {
            let offset = bar.grab(target.cursor(x, y));
            self.gesture = Some(Gesture::Bar { target, offset });
            self.move_to(event.position);
        } else if x < 0. && self.sidebar {
            if y < HEADER || self.directory.tab == Tab::Outline {
                return;
            }
            let page = ((y - HEADER + self.directory.y()) / ROW) as usize;
            if let Some(v) = &mut self.view
                && page < v.count()
            {
                v.jump(page);
                self.current = usize::MAX;
            }
        } else {
            // Only the press chooses the gesture. Dragging across whitespace
            // must still extend a selection, and crossing text must keep panning.
            let hit = v
                .hit(x, y, self.dpi, false)
                .and_then(|hit| self.text_hit(hit));
            self.reset_selection();
            if let Some(anchor) = hit {
                if event.click_count == 2 {
                    self.request_selection(SelectionRequest::Word(anchor));
                }
                self.gesture = Some(Gesture::Selecting {
                    anchor,
                    origin: event.position,
                });
            } else {
                self.gesture = Some(Gesture::Pan(event.position));
            }
        }
        cx.notify();
    }

    fn move_to(&mut self, point: Point<Pixels>) -> bool {
        let (x, y) = (num(point.x) - self.left(), num(point.y) - self.top());
        let Some(v) = &mut self.view else {
            return false;
        };
        match self.gesture {
            Some(Gesture::Selecting { anchor, origin }) => {
                // A small hand tremor while clicking should not select a glyph.
                if !matches!(self.selection_request, Some(SelectionRequest::Drag { .. }))
                    && num(point.x - origin.x).hypot(num(point.y - origin.y)) < 3.
                {
                    return false;
                }
                let old_y = v.y;
                if y < 0. || y > v.height {
                    v.scroll_to(v.x, v.y + (y - y.clamp(0., v.height)).clamp(-48., 48.));
                }
                let scrolled = old_y != v.y;
                let revision = self.revision;
                if let Some(head) = v.hit(x, y, self.dpi, true) {
                    // Keep PDFium's line-end fallback for drags into a margin.
                    let head = self.text_hit(head).unwrap_or(head);
                    self.request_selection(SelectionRequest::Drag { anchor, head });
                }
                return scrolled || revision != self.revision;
            }
            Some(Gesture::Pan(old)) => {
                if old != point {
                    v.scroll_to(v.x + num(old.x - point.x), v.y + num(old.y - point.y));
                    self.gesture = Some(Gesture::Pan(point));
                }
            }
            Some(Gesture::ResizeDirectory { offset }) => {
                return self.directory.resize(num(point.x) - PAD - offset);
            }
            Some(Gesture::Bar { target, offset }) => {
                if let Some(bar) = target.bar(v, &self.directory) {
                    let scroll = bar.scroll_at(target.cursor(x, y), offset);
                    match target {
                        ScrollTarget::Directory => *self.directory.scroll_mut() = scroll,
                        ScrollTarget::Vertical => v.scroll_to(v.x, scroll),
                        ScrollTarget::Horizontal => v.scroll_to(scroll, v.y),
                    }
                }
            }
            Some(Gesture::DragTranslation(drag)) => {
                drag.update(point, v, &self.selection, &mut self.popup_placement);
            }
            None => {}
        }
        true
    }

    pub(super) fn motion(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            if event.pressed_button.is_none() {
                self.gesture = None;
            } else if !self.move_to(event.position) {
                return;
            }
            cx.notify();
        }
    }

    pub(super) fn up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.gesture.is_some() {
            self.move_to(event.position);
            if matches!(self.gesture.take(), Some(Gesture::Selecting { .. }))
                && event.button == MouseButton::Left
                && self.auto_translate
                && self.selection_request.is_some()
            {
                // PDFium may finish the last range before or after mouse-up.
                // Arm only the released range, never a drag preview.
                if self.resolved == self.revision {
                    self.translate_selection();
                } else {
                    self.translate_when_ready = true;
                }
            }
            cx.notify();
        }
    }
}
