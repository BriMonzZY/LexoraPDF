//! Continuous layout in logical pixels. Cumulative offsets are f64 so the
//! last page of a long book is just as precise as the first.
use reader_core::{CACHE_BYTES, Destination, Hit, PageOffset, PageSize, RenderSpec};
use std::ops::Range;

mod scrollbar;
pub use scrollbar::Scrollbar;
mod outline;
pub use outline::Outline;

pub const GAP: f64 = 16.;
const MARGIN: f64 = 22.;
const PX_PER_PT: f64 = 96. / 72.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    Width,
    Scale(f64),
}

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
    offset: PageOffset,
    pending: Option<Destination>,
}

impl Layout {
    pub fn new(pages: usize, first: &[PageSize], width: f64, height: f64) -> Self {
        let mut sizes = vec![first[0]; pages];
        sizes[..first.len()].copy_from_slice(first);
        let mut view = Self {
            sizes,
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
        for size in &self.sizes {
            let w = match self.zoom {
                Zoom::Width => (self.width - 2. * MARGIN).max(1.),
                Zoom::Scale(factor) => (size.w * PX_PER_PT * factor).max(1.),
            };
            let h = (size.h * w / size.w).max(1.);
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
        self.sizes[page]
    }
    pub fn max_x(&self) -> f64 {
        (self.content_w - self.width).max(0.)
    }
    pub fn max_y(&self) -> f64 {
        (self.content_h - self.height).max(0.)
    }
    pub fn scale(&self, page: usize) -> f64 {
        self.rects[page].w / self.sizes[page].w / PX_PER_PT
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

    pub fn jump(&mut self, page: usize) {
        self.place(Jump {
            page: page.min(self.count() - 1),
            offset: PageOffset::default(),
            pending: None,
        });
    }

    pub fn jump_bookmark(&mut self, target: Destination) {
        if target.page >= self.count() {
            return;
        }
        self.navigation += 1;
        self.place(Jump {
            page: target.page,
            offset: PageOffset::default(),
            pending: (target.left.is_some() || target.top.is_some()).then_some(target),
        });
    }

    pub fn pending_location(&self) -> Option<(u64, Destination)> {
        Some((self.navigation, self.jumped?.pending?))
    }

    /// Wheel input or a newer jump supersedes an outstanding PDFium conversion.
    pub fn resolve_location(&mut self, id: u64, offset: PageOffset) {
        if let Some(jump) = self.jumped
            && jump.pending.is_some()
            && self.navigation == id
        {
            self.place(Jump {
                offset,
                pending: None,
                ..jump
            });
        }
    }

    fn place(&mut self, jump: Jump) {
        let r = self.rects[jump.page];
        let x = if let Some(left) = jump.offset.left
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
        let dy = (jump.offset.top * r.h).min((r.h - 40.).max(0.));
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
        RenderSpec::fit(page, r.w * dpi, r.h * dpi, budget, false)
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
