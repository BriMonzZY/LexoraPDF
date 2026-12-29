use gpui_kit::{RenderImage, Window};
use reader_core::{CACHE_BYTES, GlyphBounds, PageBitmap, RenderSpec, TextHitMap};
use std::{collections::HashMap, sync::Arc};

pub struct Frame {
    pub spec: RenderSpec,
    pub image: Arc<RenderImage>,
    pub text: TextHitMap,
    bytes: usize,
}

#[derive(Default)]
pub struct Cache {
    entries: HashMap<(usize, bool), Frame>,
    pub bytes: usize,
    pub peak: usize,
    pub released: usize,
}

impl Cache {
    pub fn get(&self, page: usize, thumbnail: bool) -> Option<&Frame> {
        self.entries.get(&(page, thumbnail))
    }

    pub fn contains(&self, spec: RenderSpec) -> bool {
        self.get(spec.page, spec.thumbnail)
            .is_some_and(|f| f.spec == spec)
    }

    fn remove(&mut self, key: (usize, bool), window: &mut Window) {
        if let Some(old) = self.entries.remove(&key) {
            self.bytes -= old.bytes;
            self.released += 1;
            let _ = window.drop_image(old.image);
        }
    }

    pub fn clear(&mut self, window: &mut Window) {
        for (_, f) in self.entries.drain() {
            let _ = window.drop_image(f.image);
        }
        *self = Self::default();
    }

    pub fn trim(&mut self, visible: std::ops::Range<usize>, window: &mut Window) {
        // A sharp raster far from the viewport competes with the GPU atlas.
        // Keep two recently visited pages on each side of the visible range.
        let keep = visible.start.saturating_sub(2)..visible.end + 2;
        let expired: Vec<_> = self
            .entries
            .keys()
            .copied()
            .filter(|(page, thumb)| !thumb && !keep.contains(page))
            .collect();
        for key in expired {
            self.remove(key, window);
        }
    }

    pub fn insert(&mut self, bitmap: PageBitmap, wanted: &[RenderSpec], window: &mut Window) {
        let spec = bitmap.spec;
        let key = (spec.page, spec.thumbnail);
        if spec.bytes() != Some(bitmap.bgra.len()) {
            return;
        }
        let bytes = bitmap.bgra.len() + bitmap.text.glyphs.capacity() * size_of::<GlyphBounds>();
        self.remove(key, window);
        // Prefer discarding obsolete resolutions and distant pages before
        // anything visible. A zoom preview lives until its replacement arrives.
        while self.bytes + bytes > CACHE_BYTES {
            let victim = self
                .entries
                .iter()
                .filter(|(_, f)| !wanted.contains(&f.spec))
                .max_by_key(|(_, f)| f.spec.page.abs_diff(spec.page))
                .map(|(k, _)| *k);
            if let Some(k) = victim {
                self.remove(k, window);
            } else {
                return;
            }
        }
        let pixels = image::RgbaImage::from_raw(spec.w, spec.h, bitmap.bgra).unwrap();
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
        self.entries.insert(
            key,
            Frame {
                spec,
                image,
                bytes,
                text: bitmap.text,
            },
        );
        self.bytes += bytes;
        self.peak = self.peak.max(self.bytes);
    }
}
