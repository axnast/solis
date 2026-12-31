//! Convolution, blur, sharpen, noise and stylize filters. All operate in place on a
//! [`Surface`] with separable kernels where possible and read from a copy to remain
//! single-pass deterministic.

use crate::surface::Surface;

/// 3×3 box blur.
pub fn box_blur(s: &mut Surface, radius: u32) {
    if radius == 0 {
        return;
    }
    let r = radius as i32;
    let (w, h) = (s.width as i32, s.height as i32);
    let src = s.data.clone();
    // Horizontal
    let mut tmp = vec![0u8; src.len()];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for dx in -r..=r {
                let sx = (x + dx).clamp(0, w - 1) as usize;
                let i = (y as usize * w as usize + sx) * 4;
                for c in 0..4 {
                    acc[c] += src[i + c] as u32;
                }
                n += 1;
            }
            let o = (y as usize * w as usize + x as usize) * 4;
            for c in 0..4 {
                tmp[o + c] = (acc[c] / n) as u8;
            }
        }
    }
    // Vertical
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for dy in -r..=r {
                let sy = (y + dy).clamp(0, h - 1) as usize;
                let i = (sy * w as usize + x as usize) * 4;
                for c in 0..4 {
                    acc[c] += tmp[i + c] as u32;
                }
                n += 1;
            }
            let o = (y as usize * w as usize + x as usize) * 4;
            for c in 0..4 {
                s.data[o + c] = (acc[c] / n) as u8;
            }
        }
    }
}

/// Approximate Gaussian blur via three box passes (radius derived from sigma).
pub fn gaussian_blur(s: &mut Surface, sigma: f32) {
    if sigma <= 0.05 {
        return;
    }
    // Box radius for an equivalent Gaussian per Ivan Kutskir's approximation.
    let boxes = 3;
    let w_ideal = (12.0 * sigma * sigma / boxes as f32 + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma
        - boxes as f32 * wl as f32 * wl as f32
        - 4.0 * boxes as f32 * wl as f32
        - 3.0 * boxes as f32)
        / (-4.0 * wl as f32 - 4.0);
    for i in 0..boxes {
        let m = m_ideal.round() as i32;
        let r = if i < m { (wl - 1) / 2 } else { (wu - 1) / 2 };
        box_blur(s, r.max(0) as u32);
    }
}

/// Unsharp mask: `amount` in 0..1, `radius` in px.
pub fn unsharp_mask(s: &mut Surface, amount: f32, radius: f32) {
    if amount <= 0.0 {
        return;
    }
    let mut blurred = s.clone();
    gaussian_blur(&mut blurred, radius);
    for (i, px) in s.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let base = i * 4;
        for c in 0..3 {
            let orig = px[c] as f32;
            let blur = blurred.data[base + c] as f32;
            let v = orig + (orig - blur) * amount;
            px[c] = v.clamp(0.0, 255.0) as u8;
        }
    }
}

/// Generic 3×3 convolution with a kernel and divisor.
pub fn convolve3(s: &mut Surface, kernel: [f32; 9], divisor: f32, bias: f32) {
    let (w, h) = (s.width as i32, s.height as i32);
    let src = s.data.clone();
    let div = if divisor.abs() < 1e-6 { 1.0 } else { divisor };
    for y in 0..h {
        for x in 0..w {
            let mut acc = [bias; 3];
            let mut k = 0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let sx = (x + dx).clamp(0, w - 1) as usize;
                    let sy = (y + dy).clamp(0, h - 1) as usize;
                    let i = (sy * w as usize + sx) * 4;
                    let weight = kernel[k];
                    k += 1;
                    for c in 0..3 {
                        acc[c] += src[i + c] as f32 * weight;
                    }
                }
            }
            let o = (y as usize * w as usize + x as usize) * 4;
            for c in 0..3 {
                s.data[o + c] = (acc[c] / div).clamp(0.0, 255.0) as u8;
            }
        }
    }
}

pub fn sharpen(s: &mut Surface, amount: f32) {
    let a = amount.clamp(0.0, 3.0);
    let center = 1.0 + 4.0 * a;
    let k = [0.0, -a, 0.0, -a, center, -a, 0.0, -a, 0.0];
    convolve3(s, k, 1.0, 0.0);
}

pub fn emboss(s: &mut Surface) {
    convolve3(
        s,
        [-2.0, -1.0, 0.0, -1.0, 1.0, 1.0, 0.0, 1.0, 2.0],
        1.0,
        128.0,
    );
}

/// Edge detection (Sobel magnitude, grayscale output).
pub fn sobel_edges(s: &mut Surface) {
    let (w, h) = (s.width as i32, s.height as i32);
    let src = s.data.clone();
    for y in 0..h {
        for x in 0..w {
            let mut gx = 0f32;
            let mut gy = 0f32;
            let kx = [-1.0, 0.0, 1.0, -2.0, 0.0, 2.0, -1.0, 0.0, 1.0];
            let ky = [-1.0, -2.0, -1.0, 0.0, 0.0, 0.0, 1.0, 2.0, 1.0];
            let mut k = 0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let sx = (x + dx).clamp(0, w - 1) as usize;
                    let sy = (y + dy).clamp(0, h - 1) as usize;
                    let i = (sy * w as usize + sx) * 4;
                    let lum = 0.299 * src[i] as f32
                        + 0.587 * src[i + 1] as f32
                        + 0.114 * src[i + 2] as f32;
                    gx += lum * kx[k];
                    gy += lum * ky[k];
                    k += 1;
                }
            }
            let m = (gx * gx + gy * gy).sqrt().min(255.0) as u8;
            let o = (y as usize * w as usize + x as usize) * 4;
            s.data[o] = m;
            s.data[o + 1] = m;
            s.data[o + 2] = m;
        }
    }
}

/// Deterministic monochrome/color noise.
pub fn add_noise(s: &mut Surface, amount: f32, monochrome: bool, seed: u32) {
    let mut state = seed | 1;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state as f32 / u32::MAX as f32) * 2.0 - 1.0
    };
    for px in s.data.as_chunks_mut::<4>().0 {
        let shared = next();
        for c in 0..3 {
            let n = if monochrome { shared } else { next() };
            px[c] = (px[c] as f32 + n * amount).clamp(0.0, 255.0) as u8;
        }
    }
}

/// Pixelate by averaging blocks of `block` pixels.
pub fn pixelate(s: &mut Surface, block: u32) {
    if block <= 1 {
        return;
    }
    let (w, h) = (s.width, s.height);
    let mut y = 0;
    while y < h {
        let mut x = 0;
        while x < w {
            let x1 = (x + block).min(w);
            let y1 = (y + block).min(h);
            let mut acc = [0u64; 4];
            let mut n = 0u64;
            for yy in y..y1 {
                for xx in x..x1 {
                    let c = s.get(xx, yy);
                    acc[0] += c.r as u64;
                    acc[1] += c.g as u64;
                    acc[2] += c.b as u64;
                    acc[3] += c.a as u64;
                    n += 1;
                }
            }
            if n > 0 {
                let avg = solis_color::Rgba8::new(
                    (acc[0] / n) as u8,
                    (acc[1] / n) as u8,
                    (acc[2] / n) as u8,
                    (acc[3] / n) as u8,
                );
                for yy in y..y1 {
                    for xx in x..x1 {
                        s.set(xx, yy, avg);
                    }
                }
            }
            x += block;
        }
        y += block;
    }
}

/// Posterize each channel to `levels` steps.
pub fn posterize(s: &mut Surface, levels: u32) {
    let levels = levels.clamp(2, 256);
    let step = 255.0 / (levels - 1) as f32;
    for px in s.data.as_chunks_mut::<4>().0 {
        for c in 0..3 {
            let v = (px[c] as f32 / step).round() * step;
            px[c] = v.clamp(0.0, 255.0) as u8;
        }
    }
}

/// Threshold to black/white at the given luminance.
pub fn threshold(s: &mut Surface, cutoff: u8) {
    for px in s.data.as_chunks_mut::<4>().0 {
        let lum = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) as u8;
        let v = if lum >= cutoff { 255 } else { 0 };
        px[0] = v;
        px[1] = v;
        px[2] = v;
    }
}

/// Median filter (3×3) for salt-and-pepper noise removal.
pub fn median3(s: &mut Surface) {
    let (w, h) = (s.width as i32, s.height as i32);
    let src = s.data.clone();
    for y in 0..h {
        for x in 0..w {
            let o = (y as usize * w as usize + x as usize) * 4;
            for c in 0..3 {
                let mut vals = [0u8; 9];
                let mut k = 0;
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let sx = (x + dx).clamp(0, w - 1) as usize;
                        let sy = (y + dy).clamp(0, h - 1) as usize;
                        vals[k] = src[(sy * w as usize + sx) * 4 + c];
                        k += 1;
                    }
                }
                vals.sort_unstable();
                s.data[o + c] = vals[4];
            }
        }
    }
}

/// Sample the surface along a stroke and average, used by the healing tool.
pub fn local_mean(s: &Surface, x: i32, y: i32, radius: i32) -> [f32; 3] {
    let mut acc = [0f32; 3];
    let mut n = 0f32;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let sx = x + dx;
            let sy = y + dy;
            if !s.in_bounds(sx, sy) {
                continue;
            }
            let c = s.get(sx as u32, sy as u32);
            acc[0] += c.r as f32;
            acc[1] += c.g as f32;
            acc[2] += c.b as f32;
            n += 1.0;
        }
    }
    if n > 0.0 {
        [acc[0] / n, acc[1] / n, acc[2] / n]
    } else {
        [0.0; 3]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solis_color::Rgba8;

    #[test]
    fn gaussian_preserves_uniform() {
        let mut s = Surface::filled(16, 16, Rgba8::new(120, 120, 120, 255));
        gaussian_blur(&mut s, 3.0);
        assert!((s.get(8, 8).r as i32 - 120).abs() <= 1);
    }

    #[test]
    fn posterize_reduces_levels() {
        let mut s = Surface::filled(4, 4, Rgba8::new(130, 130, 130, 255));
        posterize(&mut s, 2);
        assert!(s.get(0, 0).r == 0 || s.get(0, 0).r == 255);
    }

    #[test]
    fn pixelate_uniform_blocks() {
        let mut s = Surface::new(8, 8);
        for y in 0..8 {
            for x in 0..8 {
                s.set(x, y, Rgba8::new((x * 32) as u8, 0, 0, 255));
            }
        }
        pixelate(&mut s, 4);
        assert_eq!(s.get(0, 0).r, s.get(2, 2).r);
    }

    #[test]
    fn threshold_binary() {
        let mut s = Surface::new(2, 1);
        s.set(0, 0, Rgba8::new(10, 10, 10, 255));
        s.set(1, 0, Rgba8::new(240, 240, 240, 255));
        threshold(&mut s, 128);
        assert_eq!(s.get(0, 0).r, 0);
        assert_eq!(s.get(1, 0).r, 255);
    }
}
