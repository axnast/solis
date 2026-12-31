//! Dense straight-alpha RGBA8 surface with row-stride helpers.

use solis_color::{composite, BlendMode, Rgba8};
use solis_geom::{Point, Rect};
use std::ops::{Index, IndexMut};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Surface {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8, length = width*height*4.
    pub data: Vec<u8>,
}

impl Surface {
    pub fn new(width: u32, height: u32) -> Self {
        let len = width as usize * height as usize * 4;
        Self {
            width,
            height,
            data: vec![0; len],
        }
    }

    pub fn filled(width: u32, height: u32, color: Rgba8) -> Self {
        let mut s = Self::new(width, height);
        s.fill(color);
        s
    }

    pub fn from_rgba(width: u32, height: u32, data: Vec<u8>) -> Self {
        assert_eq!(
            data.len(),
            width as usize * height as usize * 4,
            "surface buffer size mismatch"
        );
        Self {
            width,
            height,
            data,
        }
    }

    pub fn len_pixels(&self) -> usize {
        self.width as usize * self.height as usize
    }

    pub fn bytes(&self) -> usize {
        self.data.len()
    }

    pub fn fill(&mut self, color: Rgba8) {
        for px in self.data.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[color.r, color.g, color.b, color.a]);
        }
    }

    #[inline]
    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as u32) < self.width && (y as u32) < self.height
    }

    #[inline]
    pub fn index(&self, x: u32, y: u32) -> usize {
        ((y * self.width + x) * 4) as usize
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> Rgba8 {
        if x >= self.width || y >= self.height {
            return Rgba8::TRANSPARENT;
        }
        let i = self.index(x, y);
        Rgba8::new(
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        )
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, c: Rgba8) {
        if x >= self.width || y >= self.height {
            return;
        }
        let i = self.index(x, y);
        self.data[i] = c.r;
        self.data[i + 1] = c.g;
        self.data[i + 2] = c.b;
        self.data[i + 3] = c.a;
    }

    /// Bilinear sample in pixel coordinates (pixel centers at +0.5).
    pub fn sample_bilinear(&self, x: f32, y: f32) -> [f32; 4] {
        let fx = x - 0.5;
        let fy = y - 0.5;
        let x0 = fx.floor() as i32;
        let y0 = fy.floor() as i32;
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let get = |ix: i32, iy: i32| -> [f32; 4] {
            if ix < 0 || iy < 0 || ix as u32 >= self.width || iy as u32 >= self.height {
                [0.0, 0.0, 0.0, 0.0]
            } else {
                self.get(ix as u32, iy as u32).to_f32()
            }
        };
        let c00 = get(x0, y0);
        let c10 = get(x0 + 1, y0);
        let c01 = get(x0, y0 + 1);
        let c11 = get(x0 + 1, y0 + 1);
        let mut out = [0.0f32; 4];
        for i in 0..4 {
            let a = c00[i] + (c10[i] - c00[i]) * tx;
            let b = c01[i] + (c11[i] - c01[i]) * tx;
            out[i] = a + (b - a) * ty;
        }
        out
    }

    /// Crop a sub-rectangle (clamped to bounds). Out-of-bounds area is transparent.
    pub fn crop(&self, rect: Rect) -> Surface {
        let x0 = rect.x.floor() as i64;
        let y0 = rect.y.floor() as i64;
        let w = rect.w.round().max(0.0) as u32;
        let h = rect.h.round().max(0.0) as u32;
        let mut out = Surface::new(w, h);
        for yy in 0..h {
            for xx in 0..w {
                let sx = x0 + xx as i64;
                let sy = y0 + yy as i64;
                if sx >= 0 && sy >= 0 && sx < self.width as i64 && sy < self.height as i64 {
                    out.set(xx, yy, self.get(sx as u32, sy as u32));
                }
            }
        }
        out
    }

    /// Copy `src` onto `self` at integer offset `(ox, oy)` (replaces pixels, no blending).
    pub fn blit(&mut self, src: &Surface, ox: i32, oy: i32) {
        for sy in 0..src.height as i32 {
            let dy = oy + sy;
            if dy < 0 || dy >= self.height as i32 {
                continue;
            }
            for sx in 0..src.width as i32 {
                let dx = ox + sx;
                if dx < 0 || dx >= self.width as i32 {
                    continue;
                }
                let c = src.get(sx as u32, sy as u32);
                self.set(dx as u32, dy as u32, c);
            }
        }
    }

    /// Composite `src` over `self` at integer offset using the given blend mode and opacity.
    pub fn composite_over(
        &mut self,
        src: &Surface,
        ox: i32,
        oy: i32,
        mode: BlendMode,
        opacity: f32,
    ) {
        for sy in 0..src.height as i32 {
            let dy = oy + sy;
            if dy < 0 || dy >= self.height as i32 {
                continue;
            }
            for sx in 0..src.width as i32 {
                let dx = ox + sx;
                if dx < 0 || dx >= self.width as i32 {
                    continue;
                }
                let s = src.get(sx as u32, sy as u32);
                if s.a == 0 {
                    continue;
                }
                let b = self.get(dx as u32, dy as u32);
                let out = composite(mode, b.to_f32(), s.to_f32(), opacity);
                self.set(
                    dx as u32,
                    dy as u32,
                    Rgba8::from_f32(out[0], out[1], out[2], out[3]),
                );
            }
        }
    }

    /// Fill pixels inside a polygon/selection mask with a solid color (source-over).
    pub fn fill_mask(&mut self, mask: &[u8], color: Rgba8, opacity: f32) {
        if mask.len() != self.len_pixels() {
            return;
        }
        for (i, px) in self.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let m = mask[i];
            if m == 0 {
                continue;
            }
            let a = (m as f32 / 255.0) * opacity;
            let b = Rgba8::new(px[0], px[1], px[2], px[3]);
            let out = composite(BlendMode::Normal, b.to_f32(), color.to_f32(), a);
            let c = Rgba8::from_f32(out[0], out[1], out[2], out[3]);
            px.copy_from_slice(&[c.r, c.g, c.b, c.a]);
        }
    }

    /// Sample a point's pixel color using nearest-neighbour (for the eyedropper).
    pub fn pick(&self, p: Point) -> Rgba8 {
        if p.x < 0.0 || p.y < 0.0 {
            return Rgba8::TRANSPARENT;
        }
        self.get(p.x.floor() as u32, p.y.floor() as u32)
    }

    /// Produce a downscaled preview no larger than `max_dim` on either axis.
    /// Uses box averaging (integer step) for speed and low memory.
    pub fn thumbnail(&self, max_dim: u32) -> Surface {
        let max_dim = max_dim.max(1);
        let longest = self.width.max(self.height);
        if longest <= max_dim {
            return self.clone();
        }
        let scale = longest as f32 / max_dim as f32;
        let tw = ((self.width as f32 / scale).round() as u32).max(1);
        let th = ((self.height as f32 / scale).round() as u32).max(1);
        let step_x = self.width as f32 / tw as f32;
        let step_y = self.height as f32 / th as f32;
        let mut out = Surface::new(tw, th);
        for ty in 0..th {
            for tx in 0..tw {
                let x0 = (tx as f32 * step_x) as u32;
                let x1 = (((tx + 1) as f32 * step_x).ceil() as u32)
                    .min(self.width)
                    .max(x0 + 1);
                let y0 = (ty as f32 * step_y) as u32;
                let y1 = (((ty + 1) as f32 * step_y).ceil() as u32)
                    .min(self.height)
                    .max(y0 + 1);
                let mut acc = [0u64; 4];
                let mut n = 0u64;
                for y in y0..y1 {
                    for x in x0..x1 {
                        let c = self.get(x, y);
                        acc[0] += c.r as u64;
                        acc[1] += c.g as u64;
                        acc[2] += c.b as u64;
                        acc[3] += c.a as u64;
                        n += 1;
                    }
                }
                if n > 0 {
                    out.set(
                        tx,
                        ty,
                        Rgba8::new(
                            (acc[0] / n) as u8,
                            (acc[1] / n) as u8,
                            (acc[2] / n) as u8,
                            (acc[3] / n) as u8,
                        ),
                    );
                }
            }
        }
        out
    }

    /// Flip horizontally or vertically in place.
    pub fn flip(&mut self, horizontal: bool, vertical: bool) {
        if horizontal {
            for y in 0..self.height {
                for x in 0..self.width / 2 {
                    let a = self.get(x, y);
                    let b = self.get(self.width - 1 - x, y);
                    self.set(x, y, b);
                    self.set(self.width - 1 - x, y, a);
                }
            }
        }
        if vertical {
            for y in 0..self.height / 2 {
                for x in 0..self.width {
                    let a = self.get(x, y);
                    let b = self.get(x, self.height - 1 - y);
                    self.set(x, y, b);
                    self.set(x, self.height - 1 - y, a);
                }
            }
        }
    }

    /// Rotate 90° clockwise or counter-clockwise.
    pub fn rotate_90(&self, clockwise: bool) -> Surface {
        let mut out = Surface::new(self.height, self.width);
        for y in 0..self.height {
            for x in 0..self.width {
                let c = self.get(x, y);
                if clockwise {
                    out.set(self.height - 1 - y, x, c);
                } else {
                    out.set(y, self.width - 1 - x, c);
                }
            }
        }
        out
    }
}

impl Index<usize> for Surface {
    type Output = [u8];
    fn index(&self, i: usize) -> &[u8] {
        &self.data[i * 4..i * 4 + 4]
    }
}

impl IndexMut<usize> for Surface {
    fn index_mut(&mut self, i: usize) -> &mut [u8] {
        &mut self.data[i * 4..i * 4 + 4]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn set_get_roundtrip() {
        let mut s = Surface::new(8, 8);
        s.set(3, 4, Rgba8::new(10, 20, 30, 255));
        assert_eq!(s.get(3, 4), Rgba8::new(10, 20, 30, 255));
        assert_eq!(s.get(100, 100), Rgba8::TRANSPARENT);
    }
    #[test]
    fn composite_opaque() {
        let mut dst = Surface::filled(4, 4, Rgba8::new(255, 0, 0, 255));
        let src = Surface::filled(2, 2, Rgba8::new(0, 0, 255, 255));
        dst.composite_over(&src, 1, 1, BlendMode::Normal, 1.0);
        assert_eq!(dst.get(1, 1), Rgba8::new(0, 0, 255, 255));
        assert_eq!(dst.get(0, 0), Rgba8::new(255, 0, 0, 255));
    }
    #[test]
    fn thumbnail_bounded() {
        let s = Surface::filled(1000, 500, Rgba8::WHITE);
        let t = s.thumbnail(100);
        assert_eq!(t.width, 100);
        assert_eq!(t.height, 50);
    }
    #[test]
    fn flip_horizontal() {
        let mut s = Surface::new(2, 1);
        s.set(0, 0, Rgba8::new(1, 2, 3, 255));
        s.set(1, 0, Rgba8::new(4, 5, 6, 255));
        s.flip(true, false);
        assert_eq!(s.get(0, 0), Rgba8::new(4, 5, 6, 255));
    }
}
