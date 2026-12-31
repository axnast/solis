//! Blend helpers bridging `solis-color` blend modes onto dense surfaces.

use crate::surface::Surface;
use solis_color::{composite, BlendMode, Rgba8};

/// Blend `src` over `dst` in place for a region, with per-pixel opacity multiplier.
pub fn blend_surface(dst: &mut Surface, src: &Surface, mode: BlendMode, opacity: f32) {
    let w = dst.width.min(src.width);
    let h = dst.height.min(src.height);
    for y in 0..h {
        for x in 0..w {
            let s = src.get(x, y);
            if s.a == 0 {
                continue;
            }
            let b = dst.get(x, y);
            let out = composite(mode, b.to_f32(), s.to_f32(), opacity);
            dst.set(x, y, Rgba8::from_f32(out[0], out[1], out[2], out[3]));
        }
    }
}

/// Multiply a surface's alpha by a coverage mask (for layer masks).
pub fn apply_layer_mask(surface: &mut Surface, mask: &[u8]) {
    if mask.len() != surface.len_pixels() {
        return;
    }
    for (i, px) in surface.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px[3] = ((px[3] as u32 * mask[i] as u32) / 255) as u8;
    }
}

/// Convert a surface to premultiplied RGBA8 (for GPU upload paths).
pub fn premultiply(s: &Surface) -> Vec<u8> {
    let mut out = s.data.clone();
    for px in out.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
        px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
        px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiply_blend_darkens() {
        let mut dst = Surface::filled(4, 4, Rgba8::new(255, 255, 255, 255));
        let src = Surface::filled(4, 4, Rgba8::new(128, 128, 128, 255));
        blend_surface(&mut dst, &src, BlendMode::Multiply, 1.0);
        assert!(dst.get(0, 0).r < 140 && dst.get(0, 0).r > 120);
    }
    #[test]
    fn layer_mask_scales_alpha() {
        let mut s = Surface::filled(2, 1, Rgba8::new(10, 20, 30, 255));
        apply_layer_mask(&mut s, &[255, 0]);
        assert_eq!(s.get(0, 0).a, 255);
        assert_eq!(s.get(1, 0).a, 0);
    }
}
