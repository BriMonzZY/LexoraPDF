use crate::{Layout, Rect};
use reader_core::{Highlight, Selection};

const PAD: f64 = 14.; // Leave the document scrollbars usable.

impl Layout {
    pub fn overlay_bounds(&self) -> Rect {
        Rect {
            x: PAD,
            y: PAD,
            w: (self.width - PAD * 2.).max(0.),
            h: (self.height - PAD * 2.).max(0.),
        }
    }

    /// Choose the visible line nearest the moving end. Reproject on every
    /// frame, using the same page fractions and rotation as the highlights.
    pub fn selection_overlay(
        &self,
        selection: &Selection,
        width: f64,
        height: f64,
    ) -> Option<Rect> {
        const GAP: f64 = 9.;
        let bounds = self.overlay_bounds();
        let w = width.min(bounds.w);
        let h = height.min(bounds.h);
        if w <= 0. || h <= 0. {
            return None;
        }
        let visible = self.visible();
        let project = |&line: &Highlight| {
            if !visible.contains(&line.page) {
                return None;
            }
            let r = self.rect(line.page);
            let rotation = self.rotation(line.page);
            let mark = rotation.highlight(line);
            let y1 = (r.y + mark.top * r.h).max(0.);
            let y2 = (r.y + mark.bottom * r.h).min(self.height);
            if y1 >= y2 || r.x + mark.right * r.w <= 0. || r.x + mark.left * r.w >= self.width {
                return None;
            }
            Some((line, r, mark, y1, y2))
        };
        let mut focus = None;
        let mut top = self.height;
        let mut bottom: f64 = 0.;
        for (line, r, _, y1, y2) in selection.boxes.iter().filter_map(project) {
            top = top.min(y1);
            bottom = bottom.max(y2);
            if focus.is_none() || !selection.reversed {
                let edge = if selection.reversed {
                    line.left
                } else {
                    line.right
                };
                let (u, v) = self
                    .rotation(line.page)
                    .point(edge, (line.top + line.bottom) * 0.5);
                focus = Some((r.x + u * r.w, (r.y + v * r.h).clamp(y1, y2), y1, y2));
            }
        }
        let (x, y, y1, y2) = focus?;
        let max_x = (self.width - w - PAD).max(PAD);
        let max_y = (self.height - h - PAD).max(PAD);
        let above = top - h - GAP;
        let below = bottom + GAP;
        let prefer_above =
            (y1 - top) < (bottom - y2) || (y1 == top && y2 == bottom && selection.reversed);
        // At a page boundary, flipping to the far end can move the popup
        // hundreds of pixels away. Try beside the head before doing that.
        if bottom - top > 80.
            && (if prefer_above {
                above < PAD
            } else {
                below > max_y
            })
        {
            let y = (y - h * 0.5).clamp(PAD, max_y);
            let mut left = self.width;
            let mut right: f64 = 0.;
            for (_, r, mark, a, b) in selection.boxes.iter().filter_map(project) {
                if b >= y - GAP && a <= y + h + GAP {
                    left = left.min(r.x + r.w * mark.left);
                    right = right.max(r.x + r.w * mark.right);
                }
            }
            if right + GAP <= max_x || left - w - GAP >= PAD {
                let x = if right + GAP <= max_x {
                    right + GAP
                } else {
                    left - w - GAP
                };
                return Some(Rect { x, y, w, h });
            }
        }
        let y = if above >= PAD && (prefer_above || below > max_y) {
            above
        } else if below <= max_y {
            below
        } else if y1 > self.height - y2 {
            y1 - h - GAP
        } else {
            y2 + GAP
        };
        Some(Rect {
            x: (x - w * 0.5).clamp(PAD, max_x),
            y: y.clamp(PAD, max_y),
            w,
            h,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reader_core::{Highlight, PageSize, Zoom};

    #[test]
    fn endpoints_reproject_and_hide_outside_the_viewport() {
        let mut v = Layout::new(2, &[PageSize { w: 600., h: 780. }], 850., 620.);
        let line = Highlight {
            page: 0,
            left: 0.18,
            top: 0.2,
            right: 0.45,
            bottom: 0.22,
        };
        let mut selection = Selection {
            boxes: vec![
                line,
                Highlight {
                    top: 0.24,
                    bottom: 0.26,
                    ..line
                },
            ],
            ..Selection::default()
        };
        let button = v.selection_overlay(&selection, 80., 34.).unwrap();
        assert!(button.y > v.rect(0).y + v.rect(0).h * 0.26);
        v.scroll_to(0., 50.);
        assert_eq!(
            v.selection_overlay(&selection, 80., 34.).unwrap().y,
            button.y - 50.
        );
        selection.reversed = true;
        let reverse = v.selection_overlay(&selection, 80., 34.).unwrap();
        assert!(reverse.y + reverse.h < v.rect(0).y + v.rect(0).h * line.top);
        assert!(reverse.x < button.x);
        v.jump(1);
        assert!(v.selection_overlay(&selection, 80., 34.).is_none());
        v.jump(0);
        v.resize(324., 260.);
        for _ in 0..4 {
            v.rotate(true, false);
            for scale in [0.5, 1., 2.1] {
                v.zoom_at(Zoom::Scale(scale), 0., 0.);
                v.reveal(line);
                let popup = v.selection_overlay(&selection, 360., 175.).unwrap();
                assert!(popup.x >= 14. && popup.y >= 14.);
                assert!(popup.x + popup.w <= v.width - 14.);
                assert!(popup.y + popup.h <= v.height - 14.);
            }
        }
    }
}
