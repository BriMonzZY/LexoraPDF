//! Position and resize the translation popup in document viewport coordinates.
use super::*;
use gpui_kit::component::tooltip::Tooltip;
use reader_view_logic::Rect;

pub(super) const HEADER_HEIGHT: f64 = 43.;
pub(super) const BODY_PADDING: f64 = 10.;
pub(super) const TEXT_LEFT: f64 = 5.;
pub(super) const TEXT_RIGHT: f64 = 9.; // Room for the scrollbar when shrunk.
// Two borders, the header divider and the padding on both sides of the text.
const FRAME_HEIGHT: f64 = HEADER_HEIGHT + 3. + 2. * BODY_PADDING;
const FRAME_WIDTH: f64 = 2. + 2. * BODY_PADDING + TEXT_LEFT + TEXT_RIGHT;
const MIN_WIDTH: f64 = 316.; // Leave the header buttons accessible.

pub(super) fn line_height(font_size: f64) -> f64 {
    (font_size * 1.5).round()
}

fn min_height(font_size: f64) -> f64 {
    FRAME_HEIGHT + line_height(font_size)
}

/// Keep the offset from the normal placement so the popup still follows the selection.
#[derive(Default)]
pub(super) struct Placement {
    // Moving the title alone must not lock the size of a pending translation.
    size: Option<(f64, f64)>,
    dx: f64,
    dy: f64,
}

#[derive(Clone, Copy)]
pub(super) enum Handle {
    Title,
    Edge(ResizeEdge),
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    handle: Handle,
    origin: Point<Pixels>,
    start: Rect,
    min_height: f64,
}

fn fit(mut r: Rect, bounds: Rect) -> Rect {
    r.w = r.w.min(bounds.w);
    r.h = r.h.min(bounds.h);
    r.x = r.x.clamp(bounds.x, bounds.x + (bounds.w - r.w));
    r.y = r.y.clamp(bounds.y, bounds.y + (bounds.h - r.h));
    r
}

impl Drag {
    fn frame(&self, point: Point<Pixels>, bounds: Rect) -> Rect {
        use ResizeEdge::*;
        let dx = num(point.x - self.origin.x);
        let dy = num(point.y - self.origin.y);
        let mut r = fit(self.start, bounds);
        let Handle::Edge(edge) = self.handle else {
            r.x += dx;
            r.y += dy;
            return fit(r, bounds);
        };
        // Always measure from mouse-down, keeping the opposite edges stationary.
        match edge {
            Left | TopLeft | BottomLeft => {
                let delta = dx.clamp(bounds.x - r.x, (r.w - MIN_WIDTH).max(0.));
                r.x += delta;
                r.w -= delta;
            }
            Right | TopRight | BottomRight => {
                r.w = (r.w + dx).max(MIN_WIDTH).min(bounds.x + bounds.w - r.x);
            }
            _ => {}
        }
        match edge {
            Top | TopLeft | TopRight => {
                let delta = dy.clamp(bounds.y - r.y, (r.h - self.min_height).max(0.));
                r.y += delta;
                r.h -= delta;
            }
            Bottom | BottomLeft | BottomRight => {
                r.h = (r.h + dy)
                    .max(self.min_height)
                    .min(bounds.y + bounds.h - r.y);
            }
            _ => {}
        }
        r
    }

    pub(super) fn update(
        &self,
        point: Point<Pixels>,
        v: &Layout,
        selection: &Selection,
        placement: &mut Placement,
    ) {
        let r = self.frame(point, v.overlay_bounds());
        let Some(auto) = v.selection_overlay(selection, r.w, r.h) else {
            return;
        };
        if matches!(self.handle, Handle::Edge(_)) {
            placement.size = Some((r.w, r.h));
        }
        placement.dx = r.x - auto.x;
        placement.dy = r.y - auto.y;
    }
}

impl Handle {
    fn cursor(self) -> CursorStyle {
        use ResizeEdge::*;
        match self {
            Self::Title => CursorStyle::PointingHand,
            Self::Edge(Left | Right) => CursorStyle::ResizeLeftRight,
            Self::Edge(Top | Bottom) => CursorStyle::ResizeUpDown,
            Self::Edge(TopLeft | BottomRight) => CursorStyle::ResizeUpLeftDownRight,
            Self::Edge(BottomLeft | TopRight) => CursorStyle::ResizeUpRightDownLeft,
        }
    }

    pub(super) fn element(self, r: Rect, cx: &Context<Reader>) -> Div {
        div().cursor(self.cursor()).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if matches!(self, Self::Edge(_)) && e.click_count == 2 {
                    s.popup_placement = Placement::default();
                    s.gesture = None;
                } else {
                    s.gesture = Some(Gesture::DragTranslation(Drag {
                        handle: self,
                        origin: e.position,
                        start: r,
                        min_height: min_height(s.translation_font_size()),
                    }));
                }
                cx.notify();
            }),
        )
    }
}

impl Reader {
    pub(super) fn translation_font_size(&self) -> f64 {
        f64::from(self.settings.active.font_size())
    }

    pub(super) fn popup_rect(&self, v: &Layout, text: &SharedString, w: &Window) -> Option<Rect> {
        let bounds = v.overlay_bounds();
        let font_size = self.translation_font_size();
        let placement = &self.popup_placement;
        let (width, height) = placement
            .size
            .map(|(w, h)| (w, h.max(min_height(font_size))))
            .unwrap_or_else(|| Self::auto_popup_size(bounds, text, font_size, w));
        let mut r = v.selection_overlay(&self.selection, width, height)?;
        r.x += placement.dx;
        r.y += placement.dy;
        Some(fit(r, bounds))
    }

    fn auto_popup_size(
        bounds: Rect,
        text: &SharedString,
        font_size: f64,
        w: &Window,
    ) -> (f64, f64) {
        // Match the body font, line height and wrapping. Count both explicit
        // newlines and soft wraps, widening tall paragraphs before scrolling.
        let mut width = 366_f64.min(bounds.w);
        let line_height = line_height(font_size);
        let mut run = w.text_style().to_run(text.len());
        run.font = font("Microsoft YaHei UI");
        let height = loop {
            let wrap = p((width - FRAME_WIDTH).max(1.));
            let Ok(lines) = w.text_system().shape_text(
                text.clone(),
                p(font_size),
                std::slice::from_ref(&run),
                Some(wrap),
                None,
            ) else {
                break bounds.h;
            };
            let mut height = FRAME_HEIGHT;
            let mut longest = 0_f64;
            for line in &lines {
                height += num(line.size(p(line_height)).height);
                longest = longest.max(num(line.unwrapped_layout.width));
            }
            let useful_width = (longest.ceil() + FRAME_WIDTH).min(bounds.w);
            // Prefer a landscape popup that can sit above or below the
            // selection. Use the full height once widening stops helping.
            if height <= (bounds.h * 0.5).min(width * 0.75) || width >= useful_width {
                break height;
            }
            width = (width * 1.4).ceil().min(useful_width);
        };
        (width, height)
    }

    pub(super) fn resize_handles(r: Rect, cx: &Context<Self>) -> [impl IntoElement + use<>; 8] {
        let colors = palette(cx);
        use ResizeEdge::*;
        [
            (Top, "resize-top"),
            (Bottom, "resize-bottom"),
            (Left, "resize-left"),
            (Right, "resize-right"),
            (TopLeft, "resize-top-left"),
            (TopRight, "resize-top-right"),
            (BottomLeft, "resize-bottom-left"),
            (BottomRight, "resize-bottom-right"),
        ]
        .map(|(edge, id)| {
            let d = Handle::Edge(edge).element(r, cx).absolute();
            let d = match edge {
                Top => d.top_0().left_0().right_0().h(p(6.)),
                Bottom => d.bottom_0().left_0().right_0().h(p(6.)),
                Left => d.left_0().top_0().bottom_0().w(p(6.)),
                Right => d.right_0().top_0().bottom_0().w(p(6.)),
                TopLeft => d.top_0().left_0().size(p(14.)),
                TopRight => d.top_0().right_0().size(p(14.)),
                BottomLeft => d.bottom_0().left_0().size(p(14.)),
                BottomRight => d
                    .bottom_0()
                    .right_0()
                    .size(p(19.))
                    .text_color(colors.muted)
                    .hover(move |s| s.text_color(colors.accent))
                    .child(icon("resize-corner", 14.)),
            };
            d.id(id)
                .when(edge == BottomRight, |d| {
                    d.tooltip(|w, cx| {
                        Tooltip::new("拖动调整大小，双击恢复自动大小和位置").build(w, cx)
                    })
                })
                .test_support()
        })
    }

    // Keep receiving motion when the pointer leaves the title or resize handle.
    pub(super) fn popup_drag_layer(&self, cx: &Context<Self>) -> Option<Div> {
        let Some(Gesture::DragTranslation(drag)) = self.gesture else {
            return None;
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .cursor(drag.handle.cursor())
                .on_mouse_move(cx.listener(Self::motion))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::up)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Drag, Handle, MIN_WIDTH, Rect, ResizeEdge, line_height, min_height, p, point};
    use ResizeEdge::*;

    const BOUNDS: Rect = Rect {
        x: 14.,
        y: 14.,
        w: 900.,
        h: 600.,
    };

    fn drag_with_font(handle: Handle, dx: f64, dy: f64, bounds: Rect, font_size: f64) -> Rect {
        let start = Rect {
            x: 100.,
            y: 150.,
            w: 400.,
            h: 240.,
        };
        Drag {
            handle,
            origin: point(p(200.), p(300.)),
            start,
            min_height: min_height(font_size),
        }
        .frame(point(p(200. + dx), p(300. + dy)), bounds)
    }

    fn drag(handle: Handle, dx: f64, dy: f64, bounds: Rect) -> Rect {
        drag_with_font(handle, dx, dy, bounds, 16.)
    }

    #[test]
    fn moving_preserves_size_and_clamps_all_edges() {
        for (dx, dy, x, y) in [
            (80., -56., 180., 94.),
            (-999., -999., 14., 14.),
            (999., 999., 514., 374.),
        ] {
            let r = drag(Handle::Title, dx, dy, BOUNDS);
            assert_eq!((r.x, r.y, r.w, r.h), (x, y, 400., 240.));
        }
    }

    #[test]
    fn only_dragged_edges_move() {
        for (edge, expected) in [
            (Left, (120., 150., 500., 390.)),
            (Right, (100., 150., 520., 390.)),
            (Top, (100., 120., 500., 390.)),
            (Bottom, (100., 150., 500., 360.)),
            (TopLeft, (120., 120., 500., 390.)),
            (TopRight, (100., 120., 520., 390.)),
            (BottomLeft, (120., 150., 500., 360.)),
            (BottomRight, (100., 150., 520., 360.)),
        ] {
            let r = drag(Handle::Edge(edge), 20., -30., BOUNDS);
            assert_eq!((r.x, r.y, r.x + r.w, r.y + r.h), expected);
        }
    }

    #[test]
    fn resizing_keeps_the_header_and_one_line_inside_the_viewport() {
        assert_eq!(line_height(16.), 24.);
        assert_eq!(line_height(24.), 36.);
        let r = drag(Handle::Edge(TopLeft), 999., 999., BOUNDS);
        assert_eq!((r.w, r.h), (MIN_WIDTH, min_height(16.)));
        assert_eq!((r.x + r.w, r.y + r.h), (500., 390.));
        let larger = drag_with_font(Handle::Edge(TopLeft), 999., 999., BOUNDS, 24.);
        assert_eq!((larger.w, larger.h), (MIN_WIDTH, min_height(24.)));
        assert!(larger.h > r.h);
        let r = drag(Handle::Edge(BottomRight), 999., 999., BOUNDS);
        assert_eq!((r.x + r.w, r.y + r.h), (914., 614.));
        let small = Rect {
            w: 200.,
            h: 70.,
            ..BOUNDS
        };
        let r = drag(Handle::Edge(BottomRight), -999., -999., small);
        assert_eq!((r.x, r.y, r.w, r.h), (14., 14., 200., 70.));
    }
}
