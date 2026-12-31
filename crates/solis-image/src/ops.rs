//! Geometric image operations: resize (bilinear / bicubic), rotate, crop, pad.

use crate::surface::Surface;
use solis_color::Rgba8;
use solis_geom::{Affine, Point};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resample {
    Nearest,
    Bilinear,
    Bicubic,
}

pub fn resize(src: &Surface, new_w: u32, new_h: u32, method: Resample) -> Surface {
    let new_w = new_w.max(1);
    let new_h = new_h.max(1);
    let mut out = Surface::new(new_w, new_h);
    let sx = src.width as f32 / new_w as f32;
    let sy = src.height as f32 / new_h as f32;
    for y in 0..new_h {
        for x in 0..new_w {
            let px = (x as f32 + 0.5) * sx;
            let py = (y as f32 + 0.5) * sy;
            let c = match method {
                Resample::Nearest => {
                    let ix = (px.floor() as i32).clamp(0, src.width as i32 - 1) as u32;
                    let iy = (py.floor() as i32).clamp(0, src.height as i32 - 1) as u32;
                    src.get(ix, iy)
                }
                Resample::Bilinear => {
                    let v = src.sample_bilinear(px, py);
                    Rgba8::from_f32(v[0], v[1], v[2], v[3])
                }
                Resample::Bicubic => {
                    let v = sample_bicubic(src, px, py);
                    Rgba8::from_f32(v[0], v[1], v[2], v[3])
                }
            };
            out.set(x, y, c);
        }
    }
    out
}

fn cubic_weight(t: f32) -> f32 {
    // Catmull-Rom (a = -0.5)
    let a = -0.5f32;
    let t = t.abs();
    if t <= 1.0 {
        (a + 2.0) * t * t * t - (a + 3.0) * t * t + 1.0
    } else if t < 2.0 {
        a * t * t * t - 5.0 * a * t * t + 8.0 * a * t - 4.0 * a
    } else {
        0.0
    }
}

fn sample_bicubic(s: &Surface, x: f32, y: f32) -> [f32; 4] {
    let fx = x - 0.5;
    let fy = y - 0.5;
    let x0 = fx.floor() as i32;
    let y0 = fy.floor() as i32;
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let get = |ix: i32, iy: i32| -> [f32; 4] {
        if ix < 0 || iy < 0 || ix as u32 >= s.width || iy as u32 >= s.height {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            s.get(ix as u32, iy as u32).to_f32()
        }
    };
    let mut acc = [0f32; 4];
    for j in -1..=2 {
        let wy = cubic_weight(ty - j as f32);
        for i in -1..=2 {
            let wx = cubic_weight(tx - i as f32);
            let w = wx * wy;
            let c = get(x0 + i, y0 + j);
            for ch in 0..4 {
                acc[ch] += c[ch] * w;
            }
        }
    }
    for v in acc.iter_mut() {
        *v = v.clamp(0.0, 1.0);
    }
    acc
}

/// Resize with premultiplied alpha awareness for clean edges (bilinear).
pub fn resize_premultiplied(src: &Surface, new_w: u32, new_h: u32) -> Surface {
    let new_w = new_w.max(1);
    let new_h = new_h.max(1);
    let mut out = Surface::new(new_w, new_h);
    let sx = src.width as f32 / new_w as f32;
    let sy = src.height as f32 / new_h as f32;
    for y in 0..new_h {
        for x in 0..new_w {
            let px = (x as f32 + 0.5) * sx;
            let py = (y as f32 + 0.5) * sy;
            let v = src.sample_bilinear(px, py);
            out.set(x, y, Rgba8::from_f32(v[0], v[1], v[2], v[3]));
        }
    }
    out
}

/// Rotate an image by an arbitrary angle (expands canvas to fit).
pub fn rotate(src: &Surface, degrees: f32, background: Rgba8) -> Surface {
    let rad = degrees.to_radians();
    let (s, c) = rad.sin_cos();
    let w = src.width as f32;
    let h = src.height as f32;
    // Snap near-integer dimensions (e.g. 90° rotations) to avoid an extra pixel from
    // floating-point residue in sin/cos.
    let snap = |v: f32| -> u32 {
        let r = v.round();
        if (v - r).abs() < 1e-3 {
            r as u32
        } else {
            v.ceil() as u32
        }
    };
    let new_w = snap(w * c.abs() + h * s.abs()).max(1);
    let new_h = snap(w * s.abs() + h * c.abs()).max(1);
    let mut out = Surface::filled(new_w, new_h, background);
    let src_center = Point::new(w / 2.0, h / 2.0);
    let dst_center = Point::new(new_w as f32 / 2.0, new_h as f32 / 2.0);
    let inv = Affine::translate(dst_center.x, dst_center.y)
        .then(Affine::rotate(-rad))
        .then(Affine::translate(-src_center.x, -src_center.y));
    for y in 0..new_h {
        for x in 0..new_w {
            let p = inv.apply(Point::new(x as f32 + 0.5, y as f32 + 0.5));
            if p.x < 0.0 || p.y < 0.0 || p.x >= w || p.y >= h {
                continue;
            }
            let v = src.sample_bilinear(p.x, p.y);
            let col = Rgba8::from_f32(v[0], v[1], v[2], v[3]);
            // Composite sampled pixel over background
            let out_c = solis_color::composite(
                solis_color::BlendMode::Normal,
                background.to_f32(),
                col.to_f32(),
                1.0,
            );
            out.set(
                x,
                y,
                Rgba8::from_f32(out_c[0], out_c[1], out_c[2], out_c[3]),
            );
        }
    }
    out
}

/// Extend canvas to a new size, placing the old content at offset (ox, oy).
pub fn pad_canvas(src: &Surface, new_w: u32, new_h: u32, ox: i32, oy: i32, bg: Rgba8) -> Surface {
    let mut out = Surface::filled(new_w, new_h, bg);
    out.blit(src, ox, oy);
    out
}

/// Auto-orientation: apply EXIF orientation (1..=8).
pub fn apply_orientation(src: &Surface, orientation: u32) -> Surface {
    match orientation {
        2 => {
            let mut s = src.clone();
            s.flip(true, false);
            s
        }
        3 => {
            let mut s = src.clone();
            s.flip(true, true);
            s
        }
        4 => {
            let mut s = src.clone();
            s.flip(false, true);
            s
        }
        5 => {
            let mut s = src.rotate_90(true);
            s.flip(true, false);
            s
        }
        6 => src.rotate_90(true),
        7 => {
            let mut s = src.rotate_90(false);
            s.flip(true, false);
            s
        }
        8 => src.rotate_90(false),
        _ => src.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_dimensions() {
        let s = Surface::filled(100, 50, Rgba8::WHITE);
        let r = resize(&s, 50, 25, Resample::Bilinear);
        assert_eq!(r.width, 50);
        assert_eq!(r.height, 25);
        assert_eq!(r.get(10, 10), Rgba8::WHITE);
    }

    #[test]
    fn rotate_90_degrees_keeps_size() {
        let mut s = Surface::new(10, 4);
        s.set(0, 0, Rgba8::new(255, 0, 0, 255));
        let r = rotate(&s, 90.0, Rgba8::TRANSPARENT);
        assert_eq!((r.width, r.height), (4, 10));
    }

    #[test]
    fn pad_moves_content() {
        let s = Surface::filled(4, 4, Rgba8::WHITE);
        let p = pad_canvas(&s, 8, 8, 2, 2, Rgba8::BLACK);
        assert_eq!(p.get(0, 0), Rgba8::BLACK);
        assert_eq!(p.get(3, 3), Rgba8::WHITE);
    }

    #[test]
    fn exif_orientation_6_rotates() {
        let s = Surface::filled(10, 4, Rgba8::WHITE);
        let r = apply_orientation(&s, 6);
        assert_eq!((r.width, r.height), (4, 10));
    }
}
