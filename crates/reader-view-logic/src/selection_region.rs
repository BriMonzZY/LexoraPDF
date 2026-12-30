use crate::{Layout, Rect};
use reader_core::Highlight;
use std::collections::BTreeMap;

/// Disjoint, page-relative rectangles in logical pixels. Each pixel of the
/// translucent selection should be painted once, even for overlapping runs.
#[derive(Default)]
pub struct SelectionRegion {
    pub fill: Vec<Rect>,
    pub outline: Vec<Rect>,
}

impl Layout {
    /// Both the drag preview and PDFium return boxes in page/reading order.
    /// Join them before rotating or clipping, so scrolling can't open a seam.
    pub fn selection_region(&self, page: usize, boxes: &[Highlight], dpi: f64) -> SelectionRegion {
        let start = boxes.partition_point(|b| b.page < page);
        let boxes = &boxes[start..];
        let boxes = &boxes[..boxes.partition_point(|b| b.page == page)];
        let size = self.sizes[page];
        let r = self.rect(page);
        let mut edges = Vec::new();
        for row in joined_rows(boxes, size.h / size.w) {
            let row = self.rotation(page).highlight(row);
            let left = (row.left * r.w * dpi).round() as i32;
            let top = (row.top * r.h * dpi).round() as i32;
            let right = ((row.right * r.w * dpi).round() as i32).max(left + 1);
            let bottom = ((row.bottom * r.h * dpi).round() as i32).max(top + 1);
            if r.y + (bottom + 1) as f64 / dpi < 0. || r.y + (top - 1) as f64 / dpi > self.height {
                continue;
            }
            // The outline is the union expanded by one device pixel minus
            // the fill. Shared edges, including partial ones, disappear.
            for pad in [0, 1] {
                edges.push((top - pad, left - pad, right + pad, pad, 1));
                edges.push((bottom + pad, left - pad, right + pad, pad, -1));
            }
        }
        edges.sort_unstable();
        let mut region = SelectionRegion::default();
        let mut active = BTreeMap::<i32, [i32; 2]>::new();
        let mut top = 0;
        for (y, left, right, pad, delta) in edges {
            if y > top && !active.is_empty() {
                region.band(&active, top, y, dpi);
            }
            top = y;
            for (x, change) in [(left, delta), (right, -delta)] {
                let counts = active.entry(x).or_default();
                counts[pad as usize] += change;
                if *counts == [0, 0] {
                    active.remove(&x);
                }
            }
        }
        region
    }
}

impl SelectionRegion {
    // Sweep the x endpoints between successive horizontal edges. A fill
    // takes precedence over any neighbouring rectangle's outline.
    fn band(&mut self, active: &BTreeMap<i32, [i32; 2]>, top: i32, bottom: i32, dpi: f64) {
        let (mut fill, mut outer, mut left) = (0, 0, 0);
        for (&x, &[fill_delta, outer_delta]) in active {
            let (was_fill, was_outer) = (fill > 0, outer > 0);
            fill += fill_delta;
            outer += outer_delta;
            if (was_fill, was_outer) == (fill > 0, outer > 0) {
                continue;
            }
            if was_fill || was_outer {
                let rect = Rect {
                    x: left as f64 / dpi,
                    y: top as f64 / dpi,
                    w: (x - left) as f64 / dpi,
                    h: (bottom - top) as f64 / dpi,
                };
                if was_fill {
                    self.fill.push(rect);
                } else {
                    self.outline.push(rect);
                }
            }
            left = x;
        }
    }
}

fn joined_rows(boxes: &[Highlight], aspect: f64) -> Vec<Highlight> {
    let mut rows: Vec<Highlight> = Vec::new();
    for &b in boxes {
        // A font change or superscript may split a line. Only bridge small
        // gaps, leaving separate labels and the column gutter uncovered.
        if let Some(a) = rows.last_mut() {
            let (h1, h2) = (a.bottom - a.top, b.bottom - b.top);
            let overlap = a.bottom.min(b.bottom) - a.top.max(b.top);
            let gap = a.left.max(b.left) - a.right.min(b.right);
            if overlap >= h1.min(h2) * 0.35 && gap <= h1.max(h2) * aspect * 0.75 {
                a.left = a.left.min(b.left);
                a.right = a.right.max(b.right);
                a.top = a.top.min(b.top);
                a.bottom = a.bottom.max(b.bottom);
                continue;
            }
        }
        rows.push(b);
    }

    // Compare original ink heights, never a row already enlarged by a
    // previous join. Keep the indentation and shorter ends of partial lines.
    let mut joined: Vec<Highlight> = Vec::new();
    for (i, &ink) in rows.iter().enumerate() {
        let height = ink.bottom - ink.top;
        let mut row = Highlight {
            top: ink.top - height * 0.16,
            bottom: ink.bottom + height * 0.16,
            ..ink
        };
        if let Some(above) = joined.last_mut() {
            let prev = rows[i - 1];
            let prev_height = prev.bottom - prev.top;
            let gap = ink.top - prev.bottom;
            if gap >= 0.
                && gap <= 1.4 * height.max(prev_height)
                && above.left < row.right
                && row.left < above.right
            {
                // Ignore small differences in side bearings on aligned lines.
                let tolerance = height.min(prev_height) * aspect * 0.15;
                if (above.left - row.left).abs() < tolerance {
                    row.left = above.left.min(row.left);
                    above.left = row.left;
                }
                if (above.right - row.right).abs() < tolerance {
                    row.right = above.right.max(row.right);
                    above.right = row.right;
                }
                if above.left == row.left && above.right == row.right {
                    above.bottom = row.bottom;
                    continue;
                }
                let middle = prev.bottom + gap * 0.5;
                above.bottom = middle;
                row.top = middle;
            }
        }
        joined.push(row);
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;
    use reader_core::{PageSize, Zoom};

    fn layout() -> Layout {
        Layout::new(2, &[PageSize { w: 300., h: 450. }], 1200., 1200.)
    }

    // At 100% the page is 400 x 600 logical pixels.
    fn line(left: f64, top: f64, right: f64, bottom: f64) -> Highlight {
        Highlight {
            page: 0,
            left: left / 400.,
            top: top / 600.,
            right: right / 400.,
            bottom: bottom / 600.,
        }
    }

    // Count layers so duplicate translucent fills also fail the test.
    fn coverage(s: &SelectionRegion, x: f64, y: f64) -> (usize, usize) {
        let count = |rects: &[Rect]| {
            rects
                .iter()
                .filter(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
                .count()
        };
        (count(&s.fill), count(&s.outline))
    }

    #[test]
    fn partial_lines_have_one_fill_and_only_exposed_edges() {
        let boxes = [
            line(80., 10., 210., 20.),
            line(20., 30., 210., 40.),
            line(20., 50., 130., 60.),
        ];
        let region = layout().selection_region(0, &boxes, 1.);
        for y in 10..60 {
            assert_eq!(coverage(&region, 100., y as f64 + 0.5), (1, 0));
        }
        assert_eq!(coverage(&region, 55., 15.), (0, 0));
        assert_eq!(coverage(&region, 55., 24.5), (0, 1));
        assert_eq!(coverage(&region, 55., 25.5), (1, 0));
        assert_eq!(coverage(&region, 160., 44.5), (1, 0));
        assert_eq!(coverage(&region, 160., 45.5), (0, 1));
        assert_eq!(coverage(&region, 160., 55.), (0, 0));
    }

    #[test]
    fn mixed_runs_and_overlapping_rows_leave_gutters_and_blank_lines_clear() {
        let boxes = [
            line(20., 20., 70., 30.),
            line(71., 17., 76., 23.), // superscript
            line(81., 20., 140., 30.),
            line(20., 29., 110., 39.),
            line(20., 80., 140., 90.),
            line(220., 80., 360., 90.),
            Highlight {
                page: 1,
                ..line(20., 50., 360., 60.)
            },
        ];
        let region = layout().selection_region(0, &boxes, 1.75);
        for y in 20..39 {
            assert_eq!(coverage(&region, 78., y as f64 + 0.5), (1, 0));
        }
        assert_eq!(coverage(&region, 73., 18.), (1, 0));
        assert_eq!(coverage(&region, 78., 55.), (0, 0));
        assert_eq!(coverage(&region, 180., 85.), (0, 0));
        assert_eq!(coverage(&region, 240., 85.), (1, 0));
    }

    #[test]
    fn aligned_lines_stay_connected_after_zoom_and_rotation() {
        let boxes = [
            line(21., 20., 200., 30.),
            line(21., 42., 199., 52.),
            line(20., 64., 200., 74.),
        ];
        let mut view = layout();
        for _ in 0..4 {
            for zoom in [0.5, 1., 1.2] {
                view.zoom_at(Zoom::Scale(zoom), 0., 0.);
                let region = view.selection_region(0, &boxes, 1.75);
                let page = view.rect(0);
                for y in 20..74 {
                    let (u, v) = view.rotation(0).point(0.25, y as f64 / 600.);
                    assert_eq!(coverage(&region, u * page.w, v * page.h), (1, 0));
                }
                assert_eq!(region.fill.len(), 1);
            }
            view.rotate(true, true);
        }
    }
}
