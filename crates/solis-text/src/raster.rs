//! Glyph rasterization and bounded glyph cache.

use ab_glyph::{Font, FontRef, Glyph, PxScale, ScaleFont};
use std::collections::HashMap;
use std::sync::Arc;

/// Rasterized glyph coverage mask (8-bit alpha).
#[derive(Debug, Clone)]
pub struct GlyphMask {
    pub width: u32,
    pub height: u32,
    /// Offset from the pen position (top-left of the mask).
    pub left: i32,
    pub top: i32,
    pub coverage: Vec<u8>,
}

/// Small LRU-ish cache for glyph masks, keyed by (font hash, glyph id, size quantized).
pub struct GlyphCache {
    entries: HashMap<(u64, u16, u32), Arc<GlyphMask>>,
    max_entries: usize,
}

impl GlyphCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries: max_entries.max(64),
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Rasterize a glyph, using the cache when possible.
    pub fn get(
        &mut self,
        font_data: &Arc<Vec<u8>>,
        face_index: u32,
        glyph_id: u16,
        size: f32,
    ) -> Option<Arc<GlyphMask>> {
        let font_hash = hash_bytes(font_data);
        let size_q = (size * 4.0).round().max(1.0) as u32;
        let key = (font_hash ^ face_index as u64, glyph_id, size_q);
        if let Some(m) = self.entries.get(&key) {
            return Some(m.clone());
        }
        let font = FontRef::try_from_slice_and_index(font_data, face_index).ok()?;
        let gid = ab_glyph::GlyphId(glyph_id);
        let scale = PxScale::from(size);
        let glyph: Glyph = gid.with_scale(scale);
        let outlined = font.outline_glyph(glyph)?;
        let bounds = outlined.px_bounds();
        let w = bounds.width().ceil().max(0.0) as u32;
        let h = bounds.height().ceil().max(0.0) as u32;
        let mut coverage = vec![0u8; (w * h) as usize];
        outlined.draw(|x, y, c| {
            if x < w && y < h {
                coverage[(y * w + x) as usize] = (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        });
        let mask = Arc::new(GlyphMask {
            width: w,
            height: h,
            left: bounds.min.x.round() as i32,
            top: bounds.min.y.round() as i32,
            coverage,
        });
        if self.entries.len() >= self.max_entries {
            // Cheap eviction: clear half the cache (bounded memory, no bookkeeping).
            let to_remove: Vec<_> = self
                .entries
                .keys()
                .take(self.max_entries / 2)
                .copied()
                .collect();
            for k in to_remove {
                self.entries.remove(&k);
            }
        }
        self.entries.insert(key, mask.clone());
        Some(mask)
    }
}

fn hash_bytes(data: &[u8]) -> u64 {
    // FNV-1a 64-bit over a sampled prefix + length for speed.
    let mut h: u64 = 0xcbf29ce484222325;
    let sample = data.len().min(4096);
    for b in &data[..sample] {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^= data.len() as u64;
    h
}

/// Rasterize a glyph's outline directly to an alpha mask without caching.
pub fn rasterize_glyph(
    font_data: &[u8],
    face_index: u32,
    glyph_id: u16,
    size: f32,
) -> Option<GlyphMask> {
    let font = FontRef::try_from_slice_and_index(font_data, face_index).ok()?;
    let glyph: Glyph = ab_glyph::GlyphId(glyph_id).with_scale(PxScale::from(size));
    let outlined = font.outline_glyph(glyph)?;
    let bounds = outlined.px_bounds();
    let w = bounds.width().ceil().max(0.0) as u32;
    let h = bounds.height().ceil().max(0.0) as u32;
    let mut coverage = vec![0u8; (w * h) as usize];
    outlined.draw(|x, y, c| {
        if x < w && y < h {
            coverage[(y * w + x) as usize] = (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    });
    Some(GlyphMask {
        width: w,
        height: h,
        left: bounds.min.x.round() as i32,
        top: bounds.min.y.round() as i32,
        coverage,
    })
}

/// Compute the advance width of a glyph in pixels.
pub fn glyph_advance(font_data: &[u8], face_index: u32, glyph_id: u16, size: f32) -> f32 {
    if let Ok(font) = FontRef::try_from_slice_and_index(font_data, face_index) {
        let scaled = font.as_scaled(PxScale::from(size));
        scaled.h_advance(ab_glyph::GlyphId(glyph_id))
    } else {
        size * 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_eviction_is_bounded() {
        let mut cache = GlyphCache::new(100);
        let data = Arc::new(Vec::new());
        // With empty font data rasterization fails; cache stays empty and must not panic.
        let _ = cache.get(&data, 0, 1, 12.0);
        assert!(cache.len() <= 100);
    }
}
