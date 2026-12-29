//! Value types shared with the UI. All page indices are zero-based internally.

pub const CACHE_BYTES: usize = 128 * 1024 * 1024;
pub const MAX_EDGE: u32 = 4096;
pub const MAX_PAGE_BYTES: usize = 32 * 1024 * 1024;

/// Bookmarks in document order. Depth zero denotes a top-level entry.
#[derive(Debug)]
pub struct Bookmark {
    pub title: String,
    pub depth: usize,
    pub target: Option<Destination>,
}

/// A local PDF destination in the original, unrotated PDF coordinate system.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Destination {
    pub page: usize,
    pub left: Option<f32>,
    pub top: Option<f32>,
}

/// Fractions of the displayed page, after PDFium applies rotation and cropping.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PageOffset {
    pub left: Option<f64>,
    pub top: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    pub w: f64,
    pub h: f64,
}

impl PageSize {
    pub fn checked(w: f64, h: f64) -> Option<Self> {
        ((1.0..=1_000_000.0).contains(&w) && (1.0..=1_000_000.0).contains(&h))
            .then_some(Self { w, h })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RenderSpec {
    pub page: usize,
    pub w: u32,
    pub h: u32,
    pub thumbnail: bool,
}

impl RenderSpec {
    /// Reserve room for all pages on screen before requesting any native bitmap.
    pub fn fit(page: usize, w: f64, h: f64, budget: usize, thumbnail: bool) -> (Self, bool) {
        let area = budget.min(MAX_PAGE_BYTES) as f64 / 4.;
        let factor = 1_f64
            .min(MAX_EDGE as f64 / w.max(h))
            .min((area / (w * h)).sqrt());
        (
            Self {
                page,
                w: (w * factor).floor().max(1.) as u32,
                h: (h * factor).floor().max(1.) as u32,
                thumbnail,
            },
            factor < 1.,
        )
    }

    pub fn bytes(self) -> Option<usize> {
        if !(1..=MAX_EDGE).contains(&self.w) || !(1..=MAX_EDGE).contains(&self.h) {
            return None;
        }
        let bytes = (self.w as usize)
            .checked_mul(self.h as usize)?
            .checked_mul(4)?;
        (bytes <= MAX_PAGE_BYTES).then_some(bytes)
    }
}

pub struct PageBitmap {
    pub spec: RenderSpec,
    /// Opaque, tightly packed BGRA. The document thread owns no part of this buffer.
    pub bgra: Vec<u8>,
    pub has_text: bool,
}

/// Point in a displayed page. Fractions refer to the rotated, cropped page,
/// independent of scroll and scale. PDFium performs both coordinate conversions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub spec: RenderSpec,
    pub u: f64,
    pub v: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    pub anchor: Hit,
    pub head: Hit,
}

#[derive(Debug, Clone, Copy)]
pub struct Highlight {
    pub page: usize,
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Debug, Default)]
pub struct Selection {
    pub text: String,
    pub boxes: Vec<Highlight>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_before_native_allocation() {
        let (mut spec, limited) = RenderSpec::fit(1, 18000., 21000., CACHE_BYTES, false);
        assert!(limited && spec.bytes().unwrap() <= MAX_PAGE_BYTES);
        spec.w = u32::MAX;
        assert_eq!(spec.bytes(), None);
        assert!(PageSize::checked(f64::NAN, 792.).is_none());
    }
}
