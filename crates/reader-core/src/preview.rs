//! Transient drag geometry only. PDFium still supplies the released selection,
//! including exact text, font runs, whitespace and byte offsets.
use crate::{
    DRAG_TOLERANCE, GlyphRect, HIGHLIGHT_GRID, Highlight, Hit, MAX_SELECTION_PAGES, Rotation,
    TextHitMap,
};

pub struct DragPreview {
    pub boxes: Vec<Highlight>,
    /// Omit the count if a page has already left the cache.
    pub characters: Option<usize>,
}

impl DragPreview {
    pub fn new<'a>(
        anchor: Hit,
        head: Hit,
        cached: impl Fn(usize) -> Option<&'a TextHitMap>,
    ) -> Option<Self> {
        let (start, end) = if anchor.spec.page <= head.spec.page {
            (anchor, head)
        } else {
            (head, anchor)
        };
        if end.spec.page - start.spec.page >= MAX_SELECTION_PAGES {
            return None;
        }
        let mut preview = Self {
            boxes: Vec::new(),
            characters: Some(0),
        };
        for page in start.spec.page..=end.spec.page {
            let Some(map) = cached(page) else {
                preview.characters = None;
                continue;
            };
            if map.glyphs.is_empty() || map.runs.is_empty() {
                continue;
            }
            // Compare (reading-order run, PDF index), not PDF indices alone.
            let mut from = if page == start.spec.page {
                map.position(start)?
            } else {
                (0, map.runs[0].characters.start)
            };
            let mut to = if page == end.spec.page {
                map.position(end)?
            } else {
                (map.runs.len() - 1, map.runs.last()?.characters.end - 1)
            };
            if from > to {
                std::mem::swap(&mut from, &mut to);
            }
            for i in from.0..=to.0 {
                let run = &map.runs[i];
                let mut range = run.characters.clone();
                if i == from.0 {
                    range.start = from.1;
                }
                if i == to.0 {
                    range.end = to.1 + 1;
                }
                let first = map.glyphs.partition_point(|g| g.index < range.start);
                let ink = map.glyphs[first..]
                    .iter()
                    .take_while(|g| g.index < range.end)
                    .map(|g| g.ink)
                    .reduce(GlyphRect::union);
                if let Some(ink) = ink {
                    if let Some(n) = &mut preview.characters {
                        // The final text joins non-empty rows with CRLF.
                        *n += range.len() + if *n > 0 && run.starts_row { 2 } else { 0 };
                    }
                    preview.boxes.push(map.highlight(page, ink)?);
                }
            }
        }
        (!preview.boxes.is_empty()).then_some(preview)
    }
}

impl GlyphRect {
    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            bottom: self.bottom.min(other.bottom),
            right: self.right.max(other.right),
            top: self.top.max(other.top),
        }
    }
}

impl TextHitMap {
    fn position(&self, hit: Hit) -> Option<(usize, usize)> {
        let index = hit.character.or_else(|| {
            // Dragging through a gap or into a margin can extend a selection,
            // but must never turn whitespace into a clickable text target.
            if self.rotation != hit.spec.rotation {
                return None;
            }
            // Match the rounded device point and expanding search windows
            // used by PDFium on release. A longer neighbouring line must not
            // win just because its last letter is closer to the page edge.
            let pixel = |f: f64, size: u32| (f * size as f64).round() / size as f64;
            let (x, y) = self.pdf_point(Hit {
                u: pixel(hit.u, hit.spec.w),
                v: pixel(hit.v, hit.spec.h),
                ..hit
            });
            let (width, height) = DRAG_TOLERANCE;
            let mut best = (true, true, f32::INFINITY);
            let mut nearest = None;
            for g in &self.glyphs {
                let r = g.ink;
                let outside_row = (r.bottom - y).max(y - r.top) > height * 0.5;
                let outside_column = (r.left - x).max(x - r.right) > width * 0.5;
                let dx = (r.left - x).abs().min((x - r.right).abs());
                let dy = (r.bottom - y).abs().min((y - r.top).abs());
                let score = (outside_row, !outside_row && outside_column, dx + dy);
                if score < best {
                    best = score;
                    nearest = Some(g.index);
                }
            }
            nearest
        })?;
        let run = self
            .runs
            .iter()
            .position(|r| r.characters.contains(&index))?;
        Some((run, index))
    }

    fn highlight(&self, page: usize, ink: GlyphRect) -> Option<Highlight> {
        // Invert the same three-corner transform as hit testing. The canvas
        // applies the user's rotation later, so keep only the PDF's /Rotate.
        let (x, y) = self.top_left;
        let (u, v) = (self.top_right.0 - x, self.top_right.1 - y);
        let (s, t) = (self.bottom_left.0 - x, self.bottom_left.1 - y);
        let det = u * t - v * s;
        if det == 0. || !det.is_finite() {
            return None;
        }
        let inverse = match self.rotation {
            Rotation::R90 => Rotation::R270,
            Rotation::R270 => Rotation::R90,
            other => other,
        };
        let project = |a: f32, b: f32| {
            let dx = a - x;
            let dy = b - y;
            let grid = HIGHLIGHT_GRID as f64;
            let fraction = |value: f32| (value.clamp(0., 1.) as f64 * grid).round() / grid;
            inverse.point(
                fraction((dx * t - dy * s) / det),
                fraction((dy * u - dx * v) / det),
            )
        };
        let (x1, y1) = project(ink.left, ink.top);
        let (x2, y2) = project(ink.right, ink.bottom);
        Some(Highlight {
            page,
            left: x1.min(x2),
            top: y1.min(y2),
            right: x1.max(x2),
            bottom: y1.max(y2),
        })
    }
}
