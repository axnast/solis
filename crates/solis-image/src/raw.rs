//! Camera RAW decoding (DNG/CR2/NEF/ARW/RAF/ORF/RW2/PEF/SRW) via `rawloader`.
//!
//! The decoded Bayer CFA is demosaiced with a bilinear filter and white-balanced
//! using the embedded as-shot multipliers. This is a genuine RAW development path;
//! it is intentionally simpler than Adobe Camera Raw's demosaicers (documented in
//! docs/limitations.md).

use crate::surface::Surface;
use solis_color::Rgba8;
use solis_core::{Result, SolisError};

pub struct RawImage {
    /// Demosaiced linear RGB (0..1 nominal), width*height*3.
    pub linear: Vec<f32>,
    pub width: u32,
    pub height: u32,
    pub camera: String,
    pub iso: u32,
    pub wb_multipliers: [f32; 4],
    pub black_levels: [u32; 4],
    pub white_levels: [u32; 4],
}

impl RawImage {
    /// Develop the RAW into an sRGB display surface with exposure and white balance controls.
    pub fn develop(&self, exposure: f32, temp_shift: f32, tint_shift: f32) -> Surface {
        let mut out = Surface::new(self.width, self.height);
        let gain = 2f32.powf(exposure);
        let r_gain = self.wb_multipliers[0] * (1.0 + temp_shift * 0.3) * (1.0 + tint_shift * 0.05);
        let g_gain = self.wb_multipliers[1] * (1.0 - tint_shift * 0.12);
        let b_gain = self.wb_multipliers[2] * (1.0 - temp_shift * 0.3) * (1.0 + tint_shift * 0.05);
        let gains = [r_gain, g_gain, b_gain];
        let n = (self.width * self.height) as usize;
        for i in 0..n {
            let mut rgb = [0f32; 3];
            for c in 0..3 {
                let v = self.linear[i * 3 + c] * gains[c] * gain;
                // Simple filmic shoulder
                let mapped = if v <= 0.8 {
                    v
                } else {
                    0.8 + (1.0 - (-(v - 0.8) * 2.5).exp()) * 0.2
                };
                rgb[c] = solis_color::linear_to_srgb(mapped.clamp(0.0, 1.0));
            }
            out.set(
                i as u32 % self.width,
                i as u32 / self.width,
                Rgba8::from_f32(rgb[0], rgb[1], rgb[2], 1.0),
            );
        }
        out
    }
}

pub fn is_raw_extension(ext: &str) -> bool {
    matches!(
        ext,
        "dng"
            | "cr2"
            | "cr3"
            | "nef"
            | "arw"
            | "raf"
            | "orf"
            | "rw2"
            | "pef"
            | "srw"
            | "3fr"
            | "iiq"
            | "x3f"
    )
}

pub fn decode_raw(bytes: &[u8]) -> Result<RawImage> {
    let raw = rawloader::decode(&mut std::io::Cursor::new(bytes))
        .map_err(|e| SolisError::invalid(format!("raw decode: {e}")))?;
    let (w, h) = (raw.width as u32, raw.height as u32);
    let data: Vec<u16> = match raw.data {
        rawloader::RawImageData::Integer(d) => d,
        rawloader::RawImageData::Float(_) => {
            return Err(SolisError::unsupported("floating-point RAW data"));
        }
    };
    if raw.cpp != 1 {
        return Err(SolisError::unsupported("non-Bayer (cpp != 1) RAW layout"));
    }
    let black = raw.blacklevels;
    let white = raw.whitelevels;
    let wb = raw.wb_coeffs;
    let cfa = raw.cfa;
    let channel_of = |x: u32, y: u32| -> usize { cfa.color_at(y as usize, x as usize) as usize };
    let scale = |v: u16, c: usize| -> f32 {
        let bl = black.get(c).copied().unwrap_or(0) as f32;
        let wl = white.get(c).copied().unwrap_or(65535) as f32;
        ((v as f32 - bl) / (wl - bl).max(1.0)).clamp(0.0, 1.0)
    };
    let raw_at = |x: i32, y: i32| -> f32 {
        let xx = x.clamp(0, w as i32 - 1) as u32;
        let yy = y.clamp(0, h as i32 - 1) as u32;
        let c = channel_of(xx, yy);
        scale(data[(yy as usize) * (w as usize) + xx as usize], c)
    };
    let _ = &scale;
    // Sample the value of a specific colour channel at (x,y) using the nearest
    // pixel of that colour in the surrounding 3×3 neighbourhood.
    let at_color = |x: i32, y: i32, want: usize| -> f32 {
        let xx = x.clamp(0, w as i32 - 1) as u32;
        let yy = y.clamp(0, h as i32 - 1) as u32;
        if channel_of(xx, yy) == want {
            return raw_at(xx as i32, yy as i32);
        }
        for r in 1..=2i32 {
            let mut sum = 0f32;
            let mut n = 0f32;
            for dy in -r..=r {
                for dx in -r..=r {
                    let cx = (xx as i32 + dx).clamp(0, w as i32 - 1) as u32;
                    let cy = (yy as i32 + dy).clamp(0, h as i32 - 1) as u32;
                    if channel_of(cx, cy) == want {
                        sum += raw_at(cx as i32, cy as i32);
                        n += 1.0;
                    }
                }
            }
            if n > 0.0 {
                return sum / n;
            }
        }
        raw_at(xx as i32, yy as i32)
    };
    let mut linear = vec![0f32; (w as usize) * (h as usize) * 3];
    for y in 0..h {
        for x in 0..w {
            let c = channel_of(x, y);
            let i = ((y as usize * w as usize) + x as usize) * 3;
            let (xi, yi) = (x as i32, y as i32);
            let g = if c == 1 {
                raw_at(xi, yi)
            } else {
                (at_color(xi - 1, yi, 1)
                    + at_color(xi + 1, yi, 1)
                    + at_color(xi, yi - 1, 1)
                    + at_color(xi, yi + 1, 1))
                    * 0.25
            };
            let r = if c == 0 {
                raw_at(xi, yi)
            } else {
                at_color(xi, yi, 0)
            };
            let b = if c == 2 {
                raw_at(xi, yi)
            } else {
                at_color(xi, yi, 2)
            };
            linear[i] = r;
            linear[i + 1] = g;
            linear[i + 2] = b;
        }
    }
    Ok(RawImage {
        linear,
        width: w,
        height: h,
        camera: format!("{} {}", raw.make.trim(), raw.model.trim()),
        iso: 0,
        wb_multipliers: [wb[0], wb[1], wb[2], wb[3]],
        black_levels: black.map(|v| v as u32),
        white_levels: white.map(|v| v as u32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_extensions() {
        assert!(is_raw_extension("dng"));
        assert!(is_raw_extension("nef"));
        assert!(!is_raw_extension("png"));
    }
    #[test]
    fn develop_white() {
        let raw = RawImage {
            linear: vec![0.5; 4 * 4 * 3],
            width: 4,
            height: 4,
            camera: "Test".into(),
            iso: 100,
            wb_multipliers: [1.0; 4],
            black_levels: [0; 4],
            white_levels: [65535; 4],
        };
        let s = raw.develop(0.0, 0.0, 0.0);
        assert!(s.get(0, 0).r > 100);
    }
}
