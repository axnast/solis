//! Pixel selections stored as 8-bit coverage masks (0 = unselected, 255 = full).

use solis_geom::{Path, Point, Rect};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub width: u32,
    pub height: u32,
    /// Coverage per pixel, length = width*height.
    pub mask: Vec<u8>,
}

impl Selection {
    pub fn empty(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            mask: vec![0; width as usize * height as usize],
        }
    }

    pub fn full(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            mask: vec![255; width as usize * height as usize],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.mask.iter().all(|v| *v == 0)
    }

    pub fn bounds(&self) -> Option<Rect> {
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut any = false;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.mask[(y * self.width + x) as usize] != 0 {
                    any = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        if any {
            Some(Rect::new(
                min_x as f32,
                min_y as f32,
                (max_x - min_x + 1) as f32,
                (max_y - min_y + 1) as f32,
            ))
        } else {
            None
        }
    }

    #[inline]
    pub fn at(&self, x: u32, y: u32) -> u8 {
        if x >= self.width || y >= self.height {
            0
        } else {
            self.mask[(y * self.width + x) as usize]
        }
    }

    pub fn rect(width: u32, height: u32, r: Rect) -> Self {
        let mut s = Self::empty(width, height);
        let x0 = r.x.max(0.0).floor() as u32;
        let y0 = r.y.max(0.0).floor() as u32;
        let x1 = (r.max_x().ceil().max(0.0) as u32).min(width);
        let y1 = (r.max_y().ceil().max(0.0) as u32).min(height);
        for y in y0..y1 {
            for x in x0..x1 {
                s.mask[(y * width + x) as usize] = 255;
            }
        }
        s
    }

    pub fn ellipse(width: u32, height: u32, r: Rect) -> Self {
        let mut s = Self::empty(width, height);
        let cx = r.center().x;
        let cy = r.center().y;
        let rx = (r.w / 2.0).max(0.01);
        let ry = (r.h / 2.0).max(0.01);
        for y in 0..height {
            for x in 0..width {
                let nx = (x as f32 + 0.5 - cx) / rx;
                let ny = (y as f32 + 0.5 - cy) / ry;
                if nx * nx + ny * ny <= 1.0 {
                    s.mask[(y * width + x) as usize] = 255;
                }
            }
        }
        s
    }

    pub fn polygon(width: u32, height: u32, path: &Path) -> Self {
        let mut s = Self::empty(width, height);
        let polys = path.flatten(0.2);
        for y in 0..height {
            for x in 0..width {
                let p = Point::new(x as f32 + 0.5, y as f32 + 0.5);
                if path.contains(p) {
                    let _ = &polys;
                    s.mask[(y * width + x) as usize] = 255;
                }
            }
        }
        s
    }

    pub fn invert(&mut self) {
        for v in self.mask.iter_mut() {
            *v = 255 - *v;
        }
    }

    /// Combine with another selection (union).
    pub fn union(&mut self, other: &Selection) {
        for (a, b) in self.mask.iter_mut().zip(other.mask.iter()) {
            *a = (*a).max(*b);
        }
    }

    pub fn subtract(&mut self, other: &Selection) {
        for (a, b) in self.mask.iter_mut().zip(other.mask.iter()) {
            *a = (*a as i32 - *b as i32).max(0) as u8;
        }
    }

    pub fn intersect(&mut self, other: &Selection) {
        for (a, b) in self.mask.iter_mut().zip(other.mask.iter()) {
            *a = (*a as u32 * *b as u32 / 255) as u8;
        }
    }

    /// Grow (positive) or shrink (negative) the selection by `px` pixels (box morphology).
    pub fn grow(&mut self, px: i32) {
        if px == 0 {
            return;
        }
        let r = px.abs();
        let src = self.mask.clone();
        let (w, h) = (self.width as i32, self.height as i32);
        let dilate = px > 0;
        for y in 0..h {
            for x in 0..w {
                let mut best = if dilate { 0u8 } else { 255u8 };
                let mut all = dilate;
                let mut any = !dilate;
                for dy in -r..=r {
                    for dx in -r..=r {
                        let sx = (x + dx).clamp(0, w - 1);
                        let sy = (y + dy).clamp(0, h - 1);
                        let v = src[(sy * w + sx) as usize];
                        if dilate {
                            if v > best {
                                best = v;
                            }
                            if v < 255 {
                                all = false;
                            }
                        } else {
                            if v < best {
                                best = v;
                            }
                            if v > 0 {
                                any = false;
                            }
                        }
                    }
                }
                self.mask[(y * w + x) as usize] = if dilate {
                    if all {
                        255
                    } else {
                        best
                    }
                } else if any {
                    255
                } else {
                    best
                };
            }
        }
    }

    /// Gaussian-ish feather by repeated box blur passes.
    pub fn feather(&mut self, radius: u32) {
        if radius == 0 {
            return;
        }
        for _ in 0..2 {
            box_blur_u8(&mut self.mask, self.width, self.height, radius);
        }
    }

    /// Convert to a path outline approximation (marching squares would be heavy; this
    /// returns the bounding rectangle of the selection for transform handles).
    pub fn as_rect(&self) -> Option<Rect> {
        self.bounds()
    }
}

pub fn box_blur_u8(data: &mut [u8], w: u32, h: u32, radius: u32) {
    let r = radius as i32;
    if r <= 0 {
        return;
    }
    let src = data.to_vec();
    let (wi, hi) = (w as i32, h as i32);
    // Horizontal pass
    let mut tmp = vec![0u8; src.len()];
    for y in 0..hi {
        let mut sum = 0i32;
        for x in -r..=r {
            sum += src[(y * wi + x.clamp(0, wi - 1)) as usize] as i32;
        }
        let win = 2 * r + 1;
        for x in 0..wi {
            tmp[(y * wi + x) as usize] = (sum / win).clamp(0, 255) as u8;
            let out_x = (x - r).clamp(0, wi - 1);
            let in_x = (x + r + 1).clamp(0, wi - 1);
            sum += src[(y * wi + in_x) as usize] as i32 - src[(y * wi + out_x) as usize] as i32;
        }
    }
    // Vertical pass
    for x in 0..wi {
        let mut sum = 0i32;
        for y in -r..=r {
            sum += tmp[(y.clamp(0, hi - 1) * wi + x) as usize] as i32;
        }
        let win = 2 * r + 1;
        for y in 0..hi {
            data[(y * wi + x) as usize] = (sum / win).clamp(0, 255) as u8;
            let out_y = (y - r).clamp(0, hi - 1);
            let in_y = (y + r + 1).clamp(0, hi - 1);
            sum += tmp[(in_y * wi + x) as usize] as i32 - tmp[(out_y * wi + x) as usize] as i32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rect_selection_bounds() {
        let s = Selection::rect(100, 100, Rect::new(10.0, 20.0, 30.0, 40.0));
        let b = s.bounds().unwrap();
        assert_eq!(b.x, 10.0);
        assert_eq!(b.y, 20.0);
        assert_eq!(b.w, 30.0);
        assert_eq!(b.h, 40.0);
    }
    #[test]
    fn invert_flips_coverage() {
        let mut s = Selection::rect(10, 10, Rect::new(0.0, 0.0, 5.0, 10.0));
        s.invert();
        assert_eq!(s.at(0, 0), 0);
        assert_eq!(s.at(9, 0), 255);
    }
    #[test]
    fn grow_expands() {
        let mut s = Selection::rect(20, 20, Rect::new(8.0, 8.0, 2.0, 2.0));
        s.grow(1);
        let b = s.bounds().unwrap();
        assert_eq!(b.x, 7.0);
        assert_eq!(b.w, 4.0);
    }
}
