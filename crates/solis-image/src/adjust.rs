//! Non-destructive image adjustments (operate on a copy, bounded and cancellable).

use crate::surface::Surface;
use solis_color::space::{linear_to_srgb, srgb_to_linear};
use solis_color::Rgba8;
use solis_core::jobs::Progress;

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Adjustments {
    /// Exposure in stops (-5..+5), applied in linear light.
    pub exposure: f32,
    /// Contrast -100..100.
    pub contrast: f32,
    /// Saturation -100..100.
    pub saturation: f32,
    /// Brightness -100..100 (gamma-like).
    pub brightness: f32,
    /// Temperature -100 (cool) .. 100 (warm).
    pub temperature: f32,
    /// Tint -100 (green) .. 100 (magenta).
    pub tint: f32,
    /// Highlights recovery -100..100.
    pub highlights: f32,
    /// Shadows lift -100..100.
    pub shadows: f32,
    /// Vibrance -100..100 (saturation weighted toward low-sat pixels).
    pub vibrance: f32,
    /// Clarity (local contrast) -100..100.
    pub clarity: f32,
    /// Hue rotation in degrees.
    pub hue: f32,
    /// Dehaze -100..100 (simple contrast in blue channel).
    pub dehaze: f32,
    /// Sharpen amount 0..200.
    pub sharpen: f32,
    /// Gaussian blur radius in pixels (0 = off).
    pub blur_radius: f32,
    /// Vignette -100..100.
    pub vignette: f32,
    /// Grain amount 0..100.
    pub grain: f32,
    /// Pixelate block size (1 = off).
    pub pixelate: u32,
}

impl Default for Adjustments {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 0.0,
            saturation: 0.0,
            brightness: 0.0,
            temperature: 0.0,
            tint: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            vibrance: 0.0,
            clarity: 0.0,
            hue: 0.0,
            dehaze: 0.0,
            sharpen: 0.0,
            blur_radius: 0.0,
            vignette: 0.0,
            grain: 0.0,
            pixelate: 1,
        }
    }
}

impl Adjustments {
    pub fn is_identity(&self) -> bool {
        self.exposure.abs() < 1e-4
            && self.contrast.abs() < 1e-4
            && self.saturation.abs() < 1e-4
            && self.brightness.abs() < 1e-4
            && self.temperature.abs() < 1e-4
            && self.tint.abs() < 1e-4
            && self.highlights.abs() < 1e-4
            && self.shadows.abs() < 1e-4
            && self.vibrance.abs() < 1e-4
            && self.clarity.abs() < 1e-4
            && self.hue.abs() < 1e-4
            && self.dehaze.abs() < 1e-4
            && self.sharpen.abs() < 1e-4
            && self.blur_radius.abs() < 1e-4
            && self.vignette.abs() < 1e-4
            && self.grain.abs() < 1e-4
            && self.pixelate <= 1
    }

    /// Apply the adjustment stack to a copy of `input`.
    pub fn apply(&self, input: &Surface, progress: Option<&Progress>) -> Surface {
        let mut out = input.clone();
        if self.is_identity() {
            return out;
        }
        if self.blur_radius > 0.05 {
            crate::filter::gaussian_blur(&mut out, self.blur_radius);
        }
        if self.pixelate > 1 {
            crate::filter::pixelate(&mut out, self.pixelate);
        }
        if self.clarity.abs() > 0.01 {
            crate::filter::unsharp_mask(&mut out, self.clarity.abs() * 0.5, 3.0);
        }
        if self.sharpen > 0.01 {
            crate::filter::unsharp_mask(&mut out, self.sharpen / 100.0, 1.2);
        }

        let w = out.width;
        let h = out.height;
        let n = out.len_pixels();
        let exposure_gain = 2f32.powf(self.exposure);
        let contrast = self.contrast / 100.0;
        let saturation = 1.0 + self.saturation / 100.0;
        let brightness = self.brightness / 100.0;
        let temp = self.temperature / 100.0;
        let tint = self.tint / 100.0;
        let highlights = self.highlights / 100.0;
        let shadows = self.shadows / 100.0;
        let vibrance = self.vibrance / 100.0;
        let hue_shift = self.hue.to_radians();
        let dehaze = self.dehaze / 100.0;
        let vignette = self.vignette / 100.0;
        let grain = self.grain / 100.0;
        let cx = w as f32 / 2.0;
        let cy = h as f32 / 2.0;
        let max_r = (cx * cx + cy * cy).sqrt().max(1.0);

        for y in 0..h {
            if let Some(p) = progress {
                if y % 32 == 0 && p.check().is_err() {
                    return out;
                }
            }
            for x in 0..w {
                let i = out.index(x, y);
                let r0 = out.data[i] as f32 / 255.0;
                let g0 = out.data[i + 1] as f32 / 255.0;
                let b0 = out.data[i + 2] as f32 / 255.0;
                // Linear light
                let mut r = srgb_to_linear(r0);
                let mut g = srgb_to_linear(g0);
                let mut b = srgb_to_linear(b0);
                // Exposure + white balance in linear
                r *= exposure_gain * (1.0 + temp * 0.25 + tint * 0.05);
                g *= exposure_gain * (1.0 - tint * 0.15);
                b *= exposure_gain * (1.0 - temp * 0.25 + tint * 0.05);
                // Dehaze: subtract a small black floor
                if dehaze.abs() > 1e-4 {
                    let floor = (0.06 * dehaze).max(-0.05);
                    r = (r - floor).max(0.0) / (1.0 - floor).max(0.1);
                    g = (g - floor).max(0.0) / (1.0 - floor).max(0.1);
                    b = (b - floor).max(0.0) / (1.0 - floor).max(0.1);
                }
                // Back to encoded
                let mut r = linear_to_srgb(r.clamp(0.0, 1.0));
                let mut g = linear_to_srgb(g.clamp(0.0, 1.0));
                let mut b = linear_to_srgb(b.clamp(0.0, 1.0));

                // Highlights / shadows luminance masks
                let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                if highlights.abs() > 1e-4 {
                    let mask = ((lum - 0.5) * 2.0).clamp(0.0, 1.0);
                    let f = 1.0 - highlights * mask * 0.6;
                    r *= f;
                    g *= f;
                    b *= f;
                }
                if shadows.abs() > 1e-4 {
                    let mask = ((0.5 - lum) * 2.0).clamp(0.0, 1.0);
                    let lift = shadows * mask * 0.35;
                    r = r + (1.0 - r) * lift;
                    g = g + (1.0 - g) * lift;
                    b = b + (1.0 - b) * lift;
                }
                // Brightness gamma
                if brightness.abs() > 1e-4 {
                    let gamma = 1.0 / (1.0 + brightness * 0.9).max(0.1);
                    r = r.clamp(0.0, 1.0).powf(gamma);
                    g = g.clamp(0.0, 1.0).powf(gamma);
                    b = b.clamp(0.0, 1.0).powf(gamma);
                }
                // Contrast around 0.5
                if contrast.abs() > 1e-4 {
                    let f = 1.0 + contrast;
                    r = ((r - 0.5) * f + 0.5).clamp(0.0, 1.0);
                    g = ((g - 0.5) * f + 0.5).clamp(0.0, 1.0);
                    b = ((b - 0.5) * f + 0.5).clamp(0.0, 1.0);
                }
                // Hue rotation (around gray axis, in YIQ-like space)
                if hue_shift.abs() > 1e-4 {
                    let (r2, g2, b2) = hue_rotate(r, g, b, hue_shift);
                    r = r2;
                    g = g2;
                    b = b2;
                }
                // Saturation & vibrance
                if (saturation - 1.0).abs() > 1e-4 || vibrance.abs() > 1e-4 {
                    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                    let maxc = r.max(g).max(b);
                    let minc = r.min(g).min(b);
                    let sat_now = if maxc > 1e-5 {
                        (maxc - minc) / maxc
                    } else {
                        0.0
                    };
                    let vib_boost = 1.0 + vibrance * (1.0 - sat_now);
                    let s = saturation * vib_boost;
                    r = (lum + (r - lum) * s).clamp(0.0, 1.0);
                    g = (lum + (g - lum) * s).clamp(0.0, 1.0);
                    b = (lum + (b - lum) * s).clamp(0.0, 1.0);
                }
                // Vignette
                if vignette.abs() > 1e-4 {
                    let dx = x as f32 + 0.5 - cx;
                    let dy = y as f32 + 0.5 - cy;
                    let d = (dx * dx + dy * dy).sqrt() / max_r;
                    let v = 1.0 - vignette * d * d * 0.9;
                    r = (r * v).clamp(0.0, 1.0);
                    g = (g * v).clamp(0.0, 1.0);
                    b = (b * v).clamp(0.0, 1.0);
                }
                // Grain (deterministic hash noise)
                if grain > 1e-4 {
                    let n = hash_noise(x, y) * grain * 0.12;
                    r = (r + n).clamp(0.0, 1.0);
                    g = (g + n).clamp(0.0, 1.0);
                    b = (b + n).clamp(0.0, 1.0);
                }
                out.data[i] = (r * 255.0 + 0.5) as u8;
                out.data[i + 1] = (g * 255.0 + 0.5) as u8;
                out.data[i + 2] = (b * 255.0 + 0.5) as u8;
            }
        }
        let _ = n;
        out
    }
}

fn hue_rotate(r: f32, g: f32, b: f32, angle: f32) -> (f32, f32, f32) {
    let (s, c) = angle.sin_cos();
    // Rodrigues rotation around the (1,1,1)/sqrt(3) axis.
    let k = 1.0 / 3.0;
    let sq = 3f32.sqrt().recip() * s;
    let m00 = c + (1.0 - c) * k;
    let m01 = (1.0 - c) * k - sq;
    let m02 = (1.0 - c) * k + sq;
    let m10 = (1.0 - c) * k + sq;
    let m11 = c + (1.0 - c) * k;
    let m12 = (1.0 - c) * k - sq;
    let m20 = (1.0 - c) * k - sq;
    let m21 = (1.0 - c) * k + sq;
    let m22 = c + (1.0 - c) * k;
    (
        (m00 * r + m01 * g + m02 * b).clamp(0.0, 1.0),
        (m10 * r + m11 * g + m12 * b).clamp(0.0, 1.0),
        (m20 * r + m21 * g + m22 * b).clamp(0.0, 1.0),
    )
}

fn hash_noise(x: u32, y: u32) -> f32 {
    let mut h = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h as f32 / u32::MAX as f32) * 2.0 - 1.0
}

/// Simple tone curve LUT application: map each channel through a 256-entry LUT.
pub fn apply_curve_lut(s: &mut Surface, lut: &[u8; 256]) {
    for px in s.data.as_chunks_mut::<4>().0 {
        px[0] = lut[px[0] as usize];
        px[1] = lut[px[1] as usize];
        px[2] = lut[px[2] as usize];
    }
}

/// Build a 256-entry LUT from a list of (x, y) control points using monotone-ish cubic.
pub fn curve_lut(points: &[(f32, f32)]) -> [u8; 256] {
    let mut lut = [0u8; 256];
    if points.len() < 2 {
        for (i, v) in lut.iter_mut().enumerate() {
            *v = i as u8;
        }
        return lut;
    }
    let mut pts: Vec<(f32, f32)> = points.to_vec();
    pts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    for (i, slot) in lut.iter_mut().enumerate() {
        let x = i as f32 / 255.0;
        let y = eval_piecewise(&pts, x);
        *slot = (y.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    }
    lut
}

fn eval_piecewise(pts: &[(f32, f32)], x: f32) -> f32 {
    if x <= pts[0].0 {
        return pts[0].1;
    }
    for w in pts.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        if x <= x1 {
            let t = if (x1 - x0).abs() < 1e-6 {
                0.0
            } else {
                (x - x0) / (x1 - x0)
            };
            return y0 + (y1 - y0) * t;
        }
    }
    pts.last().unwrap().1
}

/// Adjust a single color (used by the color picker preview).
pub fn adjust_color(c: Rgba8, a: &Adjustments) -> Rgba8 {
    let s = Surface::filled(1, 1, c);
    let out = a.apply(&s, None);
    out.get(0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_is_noop() {
        let s = Surface::filled(4, 4, Rgba8::new(100, 150, 200, 255));
        let a = Adjustments::default();
        assert!(a.is_identity());
        let out = a.apply(&s, None);
        assert_eq!(out.get(0, 0), Rgba8::new(100, 150, 200, 255));
    }
    #[test]
    fn exposure_brightens() {
        let s = Surface::filled(2, 2, Rgba8::new(100, 100, 100, 255));
        let a = Adjustments {
            exposure: 1.0,
            ..Default::default()
        };
        let out = a.apply(&s, None);
        assert!(out.get(0, 0).r > 130);
    }
    #[test]
    fn saturation_zero_is_gray() {
        let s = Surface::filled(2, 2, Rgba8::new(200, 50, 50, 255));
        let a = Adjustments {
            saturation: -100.0,
            ..Default::default()
        };
        let out = a.apply(&s, None);
        let c = out.get(0, 0);
        assert!((c.r as i32 - c.g as i32).abs() < 3);
    }
    #[test]
    fn curve_lut_identity() {
        let lut = curve_lut(&[(0.0, 0.0), (1.0, 1.0)]);
        for i in 0..=255 {
            assert_eq!(lut[i], i as u8);
        }
    }
}
