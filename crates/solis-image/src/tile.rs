//! Tiled image storage.
//!
//! Large documents are stored as fixed-size tiles (default 256×256) so that
//! operations only touch visible/affected regions. Tiles are allocated lazily:
//! empty tiles cost nothing beyond a slot in a sparse map.

use solis_color::Rgba8;
use solis_geom::Rect;
use std::collections::HashMap;

pub const DEFAULT_TILE: u32 = 256;

#[derive(Debug, Clone)]
pub struct TiledImage {
    pub width: u32,
    pub height: u32,
    pub tile_size: u32,
    tiles_x: u32,
    tiles_y: u32,
    tiles: HashMap<u32, Vec<u8>>,
    /// Monotonic revision used for cache invalidation.
    pub revision: u64,
}

impl TiledImage {
    pub fn new(width: u32, height: u32, tile_size: u32) -> Self {
        let tile_size = tile_size.max(16);
        Self {
            width,
            height,
            tile_size,
            tiles_x: (width + tile_size - 1) / tile_size,
            tiles_y: (height + tile_size - 1) / tile_size,
            tiles: HashMap::new(),
            revision: 0,
        }
    }

    pub fn tiles_x(&self) -> u32 {
        self.tiles_x
    }
    pub fn tiles_y(&self) -> u32 {
        self.tiles_y
    }
    pub fn allocated_tiles(&self) -> usize {
        self.tiles.len()
    }
    /// Approximate memory used by allocated tiles, in bytes.
    pub fn memory_bytes(&self) -> usize {
        self.tiles.len() * (self.tile_size as usize * self.tile_size as usize * 4)
    }

    fn tile_key(&self, tx: u32, ty: u32) -> u32 {
        ty * self.tiles_x + tx
    }

    fn tile(&self, tx: u32, ty: u32) -> Option<&Vec<u8>> {
        self.tiles.get(&self.tile_key(tx, ty))
    }

    fn tile_mut(&mut self, tx: u32, ty: u32) -> &mut Vec<u8> {
        let key = self.tile_key(tx, ty);
        let size = (self.tile_size * self.tile_size * 4) as usize;
        self.revision += 1;
        self.tiles.entry(key).or_insert_with(|| vec![0u8; size])
    }

    pub fn get(&self, x: u32, y: u32) -> Rgba8 {
        if x >= self.width || y >= self.height {
            return Rgba8::TRANSPARENT;
        }
        let (tx, ty) = (x / self.tile_size, y / self.tile_size);
        let (lx, ly) = (x % self.tile_size, y % self.tile_size);
        match self.tile(tx, ty) {
            Some(buf) => {
                let i = ((ly * self.tile_size + lx) * 4) as usize;
                Rgba8::new(buf[i], buf[i + 1], buf[i + 2], buf[i + 3])
            }
            None => Rgba8::TRANSPARENT,
        }
    }

    pub fn set(&mut self, x: u32, y: u32, c: Rgba8) {
        if x >= self.width || y >= self.height {
            return;
        }
        let (tx, ty) = (x / self.tile_size, y / self.tile_size);
        let (lx, ly) = (x % self.tile_size, y % self.tile_size);
        let ts = self.tile_size;
        let buf = self.tile_mut(tx, ty);
        let i = ((ly * ts + lx) * 4) as usize;
        buf[i] = c.r;
        buf[i + 1] = c.g;
        buf[i + 2] = c.b;
        buf[i + 3] = c.a;
    }

    /// Read a rectangle into a dense surface (only allocates the tiles touched).
    pub fn read_region(&self, rect: Rect) -> crate::surface::Surface {
        let x0 = rect.x.max(0.0) as u32;
        let y0 = rect.y.max(0.0) as u32;
        let x1 = (rect.max_x().max(0.0) as u32).min(self.width);
        let y1 = (rect.max_y().max(0.0) as u32).min(self.height);
        let w = x1.saturating_sub(x0);
        let h = y1.saturating_sub(y0);
        let mut out = crate::surface::Surface::new(w, h);
        for y in 0..h {
            for x in 0..w {
                out.set(x, y, self.get(x0 + x, y0 + y));
            }
        }
        out
    }

    /// Write a dense surface into the tiled image at an offset.
    pub fn write_region(&mut self, src: &crate::surface::Surface, ox: i32, oy: i32) {
        for y in 0..src.height as i32 {
            let dy = oy + y;
            if dy < 0 || dy >= self.height as i32 {
                continue;
            }
            for x in 0..src.width as i32 {
                let dx = ox + x;
                if dx < 0 || dx >= self.width as i32 {
                    continue;
                }
                self.set(dx as u32, dy as u32, src.get(x as u32, y as u32));
            }
        }
    }

    /// Convert to a dense surface (memory proportional to document size).
    pub fn to_surface(&self) -> crate::surface::Surface {
        let mut out = crate::surface::Surface::new(self.width, self.height);
        for (key, buf) in &self.tiles {
            let tx = key % self.tiles_x;
            let ty = key / self.tiles_x;
            let ts = self.tile_size;
            for ly in 0..ts {
                let y = ty * ts + ly;
                if y >= self.height {
                    break;
                }
                for lx in 0..ts {
                    let x = tx * ts + lx;
                    if x >= self.width {
                        break;
                    }
                    let i = ((ly * ts + lx) * 4) as usize;
                    out.set(x, y, Rgba8::new(buf[i], buf[i + 1], buf[i + 2], buf[i + 3]));
                }
            }
        }
        out
    }

    /// Load a dense surface into a tiled image, allocating only non-transparent tiles.
    pub fn from_surface(s: &crate::surface::Surface, tile_size: u32) -> Self {
        let mut img = Self::new(s.width, s.height, tile_size);
        for y in 0..s.height {
            for x in 0..s.width {
                let c = s.get(x, y);
                if c.a != 0 {
                    img.set(x, y, c);
                }
            }
        }
        img
    }

    /// Drop tiles entirely outside the given region (memory reclamation for huge docs).
    pub fn evict_outside(&mut self, keep: Rect) {
        let ts = self.tile_size as f32;
        let kx0 = (keep.x / ts).floor().max(0.0) as u32;
        let ky0 = (keep.y / ts).floor().max(0.0) as u32;
        let kx1 = (keep.max_x() / ts).ceil().max(0.0) as u32;
        let ky1 = (keep.max_y() / ts).ceil().max(0.0) as u32;
        self.tiles.retain(|key, _| {
            let tx = key % self.tiles_x;
            let ty = key / self.tiles_x;
            tx >= kx0 && tx <= kx1 && ty >= ky0 && ty <= ky1
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::surface::Surface;

    #[test]
    fn lazy_allocation() {
        let mut img = TiledImage::new(1024, 1024, 256);
        assert_eq!(img.allocated_tiles(), 0);
        img.set(10, 10, Rgba8::WHITE);
        assert_eq!(img.allocated_tiles(), 1);
        assert_eq!(img.get(10, 10), Rgba8::WHITE);
        assert_eq!(img.get(500, 500), Rgba8::TRANSPARENT);
    }

    #[test]
    fn surface_roundtrip() {
        let mut s = Surface::new(300, 300);
        s.set(5, 5, Rgba8::new(1, 2, 3, 255));
        s.set(290, 290, Rgba8::new(9, 8, 7, 200));
        let img = TiledImage::from_surface(&s, 256);
        let back = img.to_surface();
        assert_eq!(back.get(5, 5), Rgba8::new(1, 2, 3, 255));
        assert_eq!(back.get(290, 290), Rgba8::new(9, 8, 7, 200));
    }

    #[test]
    fn eviction_keeps_region() {
        let mut img = TiledImage::new(1024, 1024, 256);
        img.set(10, 10, Rgba8::WHITE);
        img.set(900, 900, Rgba8::WHITE);
        img.evict_outside(Rect::new(0.0, 0.0, 256.0, 256.0));
        assert_eq!(img.allocated_tiles(), 1);
        assert_eq!(img.get(10, 10), Rgba8::WHITE);
    }
}
