//! Continuous layout in logical pixels. Cumulative offsets are f64 so the
//! last page of a long book is just as precise as the first.
pub use reader_core::Zoom;
use reader_core::{
    CACHE_BYTES, Destination, Highlight, Hit, PageOffset, PageSize, ReadingProgress, RenderSpec,
    Rotation,
};
use std::{ops::Range, sync::Arc};

mod scrollbar;
mod selection;
mod selection_region;
pub use scrollbar::Scrollbar;
pub use selection_region::SelectionRegion;
mod outline;
pub use outline::Outline;

pub const GAP: f64 = 16.;
const MARGIN: f64 = 22.;
const PX_PER_PT: f64 = 96. / 72.;

#[derive(Default, Clone, Copy, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug)]
pub struct Layout {
    sizes: Vec<PageSize>,
    rotations: Arc<[Rotation]>,
    rects: Vec<Rect>,
    pub width: f64,
    pub height: f64,
    pub content_w: f64,
    pub content_h: f64,
    pub x: f64,
    pub y: f64,
    pub zoom: Zoom,
    // Several short pages can share the exact same clamped scroll position.
    jumped: Option<Jump>,
    navigation: u64,
}

#[derive(Clone, Copy, Debug)]
struct Jump {
    page: usize,
    anchor: Anchor,
}

#[derive(Clone, Copy, Debug)]
enum Anchor {
    Top,
    Pending(Destination),
    Bookmark(PageOffset),
    Match(Highlight),
    Resume { center_x: f64, top: f64 },
}

impl Layout {
    pub fn new(pages: usize, first: &[PageSize], width: f64, height: f64) -> Self {
        let mut sizes = vec![first[0]; pages];
        sizes[..first.len()].copy_from_slice(first);
        let mut view = Self {
            sizes,
            rotations: vec![Rotation::R0; pages].into(),
            rects: Vec::with_capacity(pages),
            width,
            height,
            content_w: 0.,
            content_h: 0.,
            x: 0.,
            y: 0.,
            zoom: Zoom::Scale(1.),
            jumped: None,
            navigation: 0,
        };
        view.layout();
        view.x = view.max_x() / 2.;
        view
    }

    fn layout(&mut self) {
        self.rects.clear();
        self.content_w = self.width;
        let mut y = GAP;
        for (&size, &rotation) in self.sizes.iter().zip(self.rotations.iter()) {
            let size = rotation.size(size);
            let from_width = |w: f64| {
                let w = w.max(1.);
                (w, (size.h * w / size.w).max(1.))
            };
            let (w, h) = match self.zoom {
                Zoom::Width => from_width(self.width - 2. * MARGIN),
                Zoom::Scale(factor) => from_width(size.w * PX_PER_PT * factor),
                Zoom::Height => {
                    let h = (self.height - 2. * GAP).max(1.);
                    ((size.w * h / size.h).max(1.), h)
                }
            };
            self.content_w = self.content_w.max(w + 2. * MARGIN);
            self.rects.push(Rect { x: 0., y, w, h });
            y += h + GAP;
        }
        self.content_h = y;
        for r in &mut self.rects {
            r.x = (self.content_w - r.w) / 2.;
        }
    }

    pub fn count(&self) -> usize {
        self.rects.len()
    }
    pub fn size(&self, page: usize) -> PageSize {
        self.rotation(page).size(self.sizes[page])
    }
    pub fn rotation(&self, page: usize) -> Rotation {
        self.rotations[page]
    }
    pub fn rotate(&mut self, clockwise: bool, all: bool) {
        let page = self.current();
        let range = if all { 0..self.count() } else { page..page + 1 };
        for rotation in &mut Arc::make_mut(&mut self.rotations)[range] {
            *rotation = rotation.turn(clockwise);
        }
        self.layout();
        self.x = self.max_x() / 2.;
        self.place(self.jumped.unwrap_or(Jump {
            page,
            anchor: Anchor::Top,
        }));
    }
    pub fn max_x(&self) -> f64 {
        (self.content_w - self.width).max(0.)
    }
    pub fn max_y(&self) -> f64 {
        (self.content_h - self.height).max(0.)
    }
    pub fn scale(&self, page: usize) -> f64 {
        self.rects[page].w / self.size(page).w / PX_PER_PT
    }

    pub fn can_zoom_in(&self, page: usize) -> bool {
        self.scale(page) < 5.999
    }

    pub fn can_zoom_out(&self, page: usize) -> bool {
        self.scale(page) > 0.201
    }

    pub fn rect(&self, page: usize) -> Rect {
        let r = self.rects[page];
        Rect {
            x: r.x - self.x,
            y: r.y - self.y,
            ..r
        }
    }

    pub fn scroll_to(&mut self, x: f64, y: f64) {
        self.jumped = None;
        self.x = x.clamp(0., self.max_x());
        self.y = y.clamp(0., self.max_y());
    }

    pub fn progress(&self) -> ReadingProgress {
        let page = self.current();
        let r = self.rects[page];
        ReadingProgress {
            page,
            center_x: (self.x + self.width * 0.5 - r.x) / r.w,
            top: (self.y + GAP - r.y) / r.h,
            zoom: self.zoom,
            rotations: self.rotations.clone(),
        }
    }

    pub fn restore(&mut self, progress: ReadingProgress) -> bool {
        if !progress.valid_for(self.count()) {
            return false;
        }
        self.zoom = progress.zoom;
        self.rotations = progress.rotations;
        self.layout();
        // Keep the anchor until the user navigates. Pages preceding this one
        // may still have estimated sizes when the first frame is drawn.
        self.place(Jump {
            page: progress.page,
            anchor: Anchor::Resume {
                center_x: progress.center_x,
                top: progress.top,
            },
        });
        true
    }

    pub fn jump(&mut self, page: usize) {
        self.place(Jump {
            page: page.min(self.count() - 1),
            anchor: Anchor::Top,
        });
    }

    pub fn reveal(&mut self, rect: Highlight) {
        self.place(Jump {
            page: rect.page,
            anchor: Anchor::Match(rect),
        });
    }

    pub fn jump_bookmark(&mut self, target: Destination) {
        if target.page >= self.count() {
            return;
        }
        self.navigation += 1;
        self.place(Jump {
            page: target.page,
            anchor: if target.left.is_some() || target.top.is_some() {
                Anchor::Pending(target)
            } else {
                Anchor::Top
            },
        });
    }

    pub fn pending_location(&self) -> Option<(u64, Destination)> {
        match self.jumped?.anchor {
            Anchor::Pending(target) => Some((self.navigation, target)),
            _ => None,
        }
    }

    /// Wheel input or a newer jump supersedes an outstanding PDFium conversion.
    pub fn resolve_location(&mut self, id: u64, offset: PageOffset) {
        if let Some(jump) = self.jumped
            && matches!(jump.anchor, Anchor::Pending(_))
            && self.navigation == id
        {
            self.place(Jump {
                anchor: Anchor::Bookmark(offset),
                ..jump
            });
        }
    }

    fn place(&mut self, jump: Jump) {
        let r = self.rects[jump.page];
        let rotation = self.rotation(jump.page);
        let offset = match jump.anchor {
            Anchor::Resume { center_x, top } => {
                let x = r.x + center_x * r.w - self.width * 0.5;
                let y = r.y + top * r.h - GAP;
                // A shorter viewport must not put the selected page off screen.
                let y = if y + self.height <= r.y || y >= r.y + r.h {
                    r.y - GAP
                } else {
                    y
                };
                self.scroll_to(x, y);
                self.jumped = Some(jump);
                return;
            }
            Anchor::Match(rect) => {
                let rect = rotation.highlight(rect);
                let x = if r.w <= self.width {
                    self.max_x() / 2.
                } else {
                    r.x + (rect.left + rect.right) * r.w / 2. - self.width / 2.
                };
                let y = r.y + (rect.top + rect.bottom) * r.h / 2. - self.height * 0.4;
                self.scroll_to(x, y.max(r.y - GAP));
                self.jumped = Some(jump);
                return;
            }
            Anchor::Bookmark(offset) if rotation != Rotation::R0 => {
                // FitH specifies a whole line. Use its upper end after turning.
                let x = offset
                    .left
                    .unwrap_or(if rotation == Rotation::R270 { 1. } else { 0. });
                let (left, top) = rotation.point(x, offset.top);
                PageOffset {
                    left: (offset.left.is_some() || rotation != Rotation::R180).then_some(left),
                    top,
                }
            }
            Anchor::Bookmark(offset) => offset,
            _ => PageOffset::default(),
        };
        let x = if let Some(left) = offset.left
            && r.w > self.width
        {
            r.x + (left * r.w - MARGIN).min(r.w - self.width + MARGIN)
        } else {
            self.x.clamp(
                r.x.min(r.x + r.w - self.width),
                r.x.max(r.x + r.w - self.width),
            )
        };
        // Keep the section visible even when its destination is at the foot of the page.
        let dy = (offset.top * r.h).min((r.h - 40.).max(0.));
        self.scroll_to(x, r.y + dy - GAP);
        self.jumped = Some(jump);
    }

    fn page_at(&self, y: f64) -> usize {
        self.rects
            .partition_point(|r| r.y + r.h + GAP * 0.5 < y + self.y)
            .min(self.count() - 1)
    }

    pub fn current(&self) -> usize {
        if let Some(jump) = self.jumped {
            return jump.page;
        }
        if self.y <= 0. {
            return 0;
        }
        if self.y >= self.max_y() - 0.5 {
            return self.count() - 1;
        }
        self.page_at((self.height * 0.22).min(100.))
    }

    pub fn visible(&self) -> Range<usize> {
        let start = self.rects.partition_point(|r| r.y + r.h <= self.y);
        let end = self.rects.partition_point(|r| r.y < self.y + self.height);
        start..end
    }

    pub fn raster(&self, page: usize, dpi: f64) -> (RenderSpec, bool) {
        let r = self.rects[page];
        // A quarter of the budget is left for thumbnails and old previews.
        let budget = CACHE_BYTES * 3 / 4 / (self.visible().len() + 2);
        let (mut spec, limited) = RenderSpec::fit(page, r.w * dpi, r.h * dpi, budget, false);
        spec.rotation = self.rotation(page);
        (spec, limited)
    }

    pub fn hit(&self, x: f64, y: f64, dpi: f64, clamp: bool) -> Option<Hit> {
        let page = self.page_at(y);
        let r = self.rect(page);
        let (u, v) = ((x - r.x) / r.w, (y - r.y) / r.h);
        if !clamp && (!(0. ..=1.).contains(&u) || !(0. ..=1.).contains(&v)) {
            return None;
        }
        Some(Hit {
            spec: self.raster(page, dpi).0,
            u: u.clamp(0., 1.),
            v: v.clamp(0., 1.),
            character: None,
        })
    }

    /// Keep a point in page space fixed, even when a previously unknown
    /// page above it changes size. Clamp only at document edges.
    fn reflow(&mut self, x: f64, y: f64, update: impl FnOnce(&mut Self)) {
        let page = self.page_at(y);
        let r = self.rect(page);
        let (u, v) = ((x - r.x) / r.w, (y - r.y) / r.h);
        let old_width = self.width;
        update(self);
        self.layout();
        let next = self.rects[page];
        self.scroll_to(
            next.x + u * next.w - x - (self.width - old_width) * 0.5,
            next.y + v * next.h - y,
        );
    }

    pub fn resize(&mut self, w: f64, h: f64) {
        if w != self.width || h != self.height {
            let jumped = self.jumped;
            self.reflow(self.width / 2., GAP, |v| {
                v.width = w;
                v.height = h;
            });
            if let Some(jump) = jumped {
                self.place(jump);
            }
        }
    }

    pub fn measure(&mut self, first: usize, sizes: &[PageSize]) {
        if &self.sizes[first..first + sizes.len()] != sizes {
            let jumped = self.jumped;
            self.reflow(self.width / 2., GAP, |v| {
                v.sizes[first..first + sizes.len()].copy_from_slice(sizes)
            });
            if let Some(jump) = jumped {
                self.place(jump);
            }
        }
    }

    pub fn zoom_at(&mut self, zoom: Zoom, x: f64, y: f64) {
        let zoom = match zoom {
            Zoom::Height => {
                // Show the entire targeted page vertically, even if the user
                // scrolled between pages while already fitting to height.
                let page = self.page_at(y);
                if self.zoom != zoom {
                    self.zoom = zoom;
                    self.layout();
                }
                self.x = self.max_x() / 2.;
                self.jump(page);
                return;
            }
            Zoom::Width => Zoom::Width,
            Zoom::Scale(f) => Zoom::Scale(f.clamp(0.2, 6.0)),
        };
        if zoom != self.zoom {
            self.reflow(x, y, |v| v.zoom = zoom);
        }
    }

    pub fn zoom_by(&mut self, factor: f64, x: f64, y: f64) {
        self.zoom_at(Zoom::Scale(self.scale(self.page_at(y)) * factor), x, y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: PageSize = PageSize { w: 612., h: 792. };
    const B: PageSize = PageSize { w: 792., h: 400. };

    #[test]
    fn progress_roundtrip_tracks_page_space_through_late_measurements() {
        let mut v = Layout::new(600, &[A], 790., 520.);
        v.measure(15, &[B, B]);
        v.measure(549, &[B, B, B]);
        v.rotate(true, true);
        v.jump(550);
        v.rotate(true, false);
        v.zoom_at(Zoom::Scale(1.44), 330., 150.);
        v.scroll_to(v.x + 99., v.y + 123.);
        let p = v.progress();
        assert_eq!(p.page, 550);
        assert_eq!(p.rotations[549], Rotation::R90);
        assert_eq!(p.rotations[550], Rotation::R180);
        // A later turn must not mutate the queued save.
        let (x, y) = (v.x, v.y);
        v.rotate(false, true);
        let mut resumed = Layout::new(600, &[A], 790., 520.);
        assert!(resumed.restore(p.clone()));
        resumed.measure(15, &[B, B]);
        resumed.measure(549, &[B, B, B]);
        assert_eq!(resumed.current(), 550);
        assert_eq!(resumed.zoom, p.zoom);
        assert_eq!(resumed.rotation(550), Rotation::R180);
        assert!((resumed.x - x).abs() < 1e-6 && (resumed.y - y).abs() < 1e-6);
        resumed.scroll_to(0., 0.);
        resumed.measure(10, &[B]);
        assert_eq!(resumed.current(), 0);
    }

    #[test]
    fn resume_preserves_fit_width_and_clamped_page_number() {
        let mut v = Layout::new(5, &[A], 800., 630.);
        v.zoom_at(Zoom::Width, 0., 0.);
        v.jump(2);
        v.scroll_to(0., v.y + 201.);
        let p = v.progress();
        let mut small = Layout::new(5, &[A], 460., 400.);
        assert!(small.restore(p.clone()));
        assert_eq!(small.zoom, Zoom::Width);
        assert_eq!(small.current(), 2);
        assert!((small.progress().top - p.top).abs() < 1e-9);
        assert_eq!(small.max_x(), 0.);
        small.resize(650., 580.);
        assert!((small.progress().top - p.top).abs() < 1e-9);

        v.zoom_at(Zoom::Scale(0.2), 0., 0.);
        v.jump(4);
        assert!(v.progress().top < 0.);
        small.resize(800., 630.);
        assert!(small.restore(v.progress()));
        assert_eq!(small.current(), 4);
        assert_eq!(small.y, small.max_y());
        let before = small.progress();
        for bad in [
            ReadingProgress {
                page: 5,
                ..before.clone()
            },
            ReadingProgress {
                center_x: f64::NAN,
                ..before.clone()
            },
            ReadingProgress {
                zoom: Zoom::Scale(0.),
                ..before.clone()
            },
            ReadingProgress {
                rotations: Arc::new([]),
                ..before.clone()
            },
        ] {
            assert!(!small.restore(bad));
            assert_eq!(small.progress(), before);
        }
    }

    #[test]
    fn rotation_updates_rasters_and_keeps_search_in_view() {
        let mut v = Layout::new(5, &[A, B], 500., 380.);
        let rect = Highlight {
            page: 1,
            left: 0.12,
            top: 0.84,
            right: 0.18,
            bottom: 0.87,
        };
        v.reveal(rect);
        let initial = v.raster(1, 1.).0;
        for rotation in [Rotation::R90, Rotation::R180, Rotation::R270, Rotation::R0] {
            v.rotate(true, false);
            assert_eq!(v.current(), 1);
            assert_eq!(v.rotation(0), Rotation::R0);
            assert_eq!(v.rotation(1), rotation);
            let spec = v.raster(1, 1.).0;
            assert_eq!(spec.rotation, rotation);
            assert_eq!(initial == spec, rotation == Rotation::R0);
            assert!((v.scale(1) - 1.).abs() < 1e-6);
            let r = v.rect(1);
            let mark = rotation.highlight(rect);
            assert!((0.0..v.height).contains(&(r.y + r.h * mark.top)));
            assert!((0.0..v.width).contains(&(r.x + r.w * mark.left)));
        }
        v.rotate(false, true);
        v.measure(3, &[B]);
        assert_eq!(v.size(3), PageSize { w: B.h, h: B.w });
        v.zoom_at(Zoom::Width, 100., 100.);
        assert_eq!(v.max_x(), 0.);
    }

    #[test]
    fn rotated_bookmark_uses_the_current_view_even_if_resolved_late() {
        let mut v = Layout::new(4, &[A], 500., 380.);
        v.jump_bookmark(Destination {
            page: 1,
            left: Some(153.),
            top: Some(198.),
        });
        let (id, _) = v.pending_location().unwrap();
        v.rotate(true, false);
        v.resolve_location(
            id,
            PageOffset {
                left: Some(0.25),
                top: 0.75,
            },
        );
        let r = v.rect(1);
        assert!((r.y + 0.25 * r.h - GAP).abs() < 0.001);
        assert!((r.x + 0.25 * r.w - MARGIN).abs() < 0.001);
        v.rotate(false, false);
        let r = v.rect(1);
        assert!((r.y + 0.75 * r.h - GAP).abs() < 0.001);
        v.jump(1);
        v.rotate(false, false);
        assert_eq!(v.rect(1).y, GAP);
    }

    #[test]
    fn bookmark_position_survives_reflow_but_stale_replies_do_not_move_the_view() {
        let mut v = Layout::new(8, &[A], 640., 450.);
        let target = Destination {
            page: 5,
            left: None,
            top: Some(396.),
        };
        v.jump_bookmark(target);
        let (old, _) = v.pending_location().unwrap();
        v.jump_bookmark(target);
        let (id, _) = v.pending_location().unwrap();
        let offset = PageOffset {
            left: None,
            top: 0.5,
        };
        v.resolve_location(old, offset);
        assert_eq!(v.rect(5).y, GAP);
        v.resolve_location(id, offset);
        v.measure(1, &[B]);
        v.resize(920., 500.);
        assert_eq!(v.rect(5).y, GAP - v.rect(5).h * 0.5);
        v.jump_bookmark(target);
        let (id, _) = v.pending_location().unwrap();
        v.scroll_to(0., 100.);
        v.resolve_location(id, offset);
        assert_eq!(v.y, 100.);
        assert_eq!(v.pending_location(), None);
    }

    #[test]
    fn short_pages_are_individually_addressable() {
        let mut v = Layout::new(4, &[A, B], 750., 1400.);
        v.zoom_at(Zoom::Scale(0.2), 0., 0.);
        for i in (0..4).rev() {
            v.jump(i);
            assert_eq!(v.current(), i);
        }
        v.zoom_at(Zoom::Width, 0., 0.);
        v.resize(726., 447.);
        assert_eq!(v.max_x(), 0.);
    }

    #[test]
    fn cursor_stays_on_the_same_text_and_dpi_only_affects_pixels() {
        let mut v = Layout::new(8, &[A, B], 640., 450.);
        v.jump(3);
        assert_eq!(v.visible().start, 3);
        let a = v.hit(291., 243., 1., false).unwrap();
        v.zoom_by(1.25, 291., 243.);
        let b = v.hit(291., 243., 1.5, false).unwrap();
        assert!((a.u - b.u).abs() < 1e-9 && (a.v - b.v).abs() < 1e-9);
        assert_eq!(b.spec.w, 1530);
        assert_eq!(a.spec.page, b.spec.page);
    }

    #[test]
    fn fit_height_aligns_the_clicked_page_and_tracks_viewport_and_rotation() {
        let mut v = Layout::new(3, &[A, B, A], 640., 510.);
        v.scroll_to(0., v.rect(1).y - 320.);
        assert_eq!(v.current(), 0);
        v.zoom_at(Zoom::Height, 210., 380.);
        assert_eq!(v.current(), 1);
        assert_eq!(v.visible(), 1..2);
        assert_eq!(v.rect(1).y, GAP);
        assert_eq!(v.rect(1).h, v.height - 2. * GAP);
        assert!((v.rect(1).w / v.rect(1).h - B.w / B.h).abs() < 1e-9);
        assert!((v.rect(1).x + v.rect(1).w / 2. - v.width / 2.).abs() < 1e-9);

        v.resize(820., 650.);
        v.rotate(true, false);
        assert_eq!(v.rect(1).y, GAP);
        assert_eq!(v.rect(1).h, v.height - 2. * GAP);
        assert!((v.rect(1).w / v.rect(1).h - B.h / B.w).abs() < 1e-9);
        v.scroll_to(v.x, v.y + 290.);
        v.zoom_at(Zoom::Height, 410., 500.);
        assert_eq!(v.visible(), 2..3);
        assert_eq!(v.rect(2).y, GAP);

        let mut restored = Layout::new(3, &[A], 720., 540.);
        assert!(restored.restore(v.progress()));
        restored.measure(1, &[B]);
        assert_eq!(restored.zoom, Zoom::Height);
        assert_eq!(restored.rect(2).y, GAP);
        assert_eq!(restored.rect(2).h, 540. - 2. * GAP);
    }

    #[test]
    fn fit_width_and_late_measurements() {
        let mut v = Layout::new(10000, &[A], 901., 710.);
        v.zoom_at(Zoom::Width, 420., GAP);
        v.jump(7654);
        v.measure(3, &[B, B]);
        v.resize(724., 600.);
        assert_eq!(v.current(), 7654);
        assert_eq!(v.rect(7654).y, GAP);
        assert_eq!(v.rect(3).w, v.rect(7654).w);
        assert_eq!(v.max_x(), 0.);
        assert!(v.visible().len() <= 2);
        assert!(v.hit(5., 100., 1., false).is_none());
        v.jump(usize::MAX);
        assert_eq!(v.current(), 9999);
    }
}
