//! HDR image support: Radiance RGBE (.hdr) and OpenEXR reading/writing.
//! Tone-mapping to 8-bit uses a simple Reinhard operator for display.

use crate::surface::Surface;
use solis_color::{linear_to_srgb, Rgba8};
use solis_core::{Result, SolisError};
use std::io::Cursor;

/// Tone-map linear HDR RGB to a display-referred surface.
pub fn tonemap(linear: &[f32], width: u32, height: u32, exposure: f32) -> Surface {
    let mut out = Surface::new(width, height);
    let n = (width * height) as usize;
    let gain = 2f32.powf(exposure);
    for i in 0..n.min(linear.len() / 3) {
        let mut rgb = [0f32; 3];
        for c in 0..3 {
            let v = linear[i * 3 + c] * gain;
            // Reinhard
            let mapped = v / (1.0 + v);
            rgb[c] = linear_to_srgb(mapped.clamp(0.0, 1.0));
        }
        out.set(
            i as u32 % width,
            i as u32 / width,
            Rgba8::from_f32(rgb[0], rgb[1], rgb[2], 1.0),
        );
    }
    out
}

pub fn decode_exr(bytes: &[u8]) -> Result<Surface> {
    use exr::prelude::*;
    let img = read()
        .no_deep_data()
        .largest_resolution_level()
        .all_channels()
        .first_valid_layer()
        .all_attributes()
        .from_buffered(Cursor::new(bytes))
        .map_err(|e| SolisError::invalid(format!("exr decode: {e}")))?;
    let w = img.layer_data.size.0 as u32;
    let h = img.layer_data.size.1 as u32;
    let n = (w * h) as usize;
    let mut linear = vec![0f32; n * 3];
    for ch in &img.layer_data.channel_data.list {
        let name = format!("{}", ch.name);
        let cidx = match name.as_str() {
            "R" | "r" => Some(0usize),
            "G" | "g" => Some(1),
            "B" | "b" => Some(2),
            _ => None,
        };
        if let Some(ci) = cidx {
            let vals: Vec<f32> = match &ch.sample_data {
                FlatSamples::F16(v) => v.iter().map(|x| x.to_f32()).collect(),
                FlatSamples::F32(v) => v.clone(),
                FlatSamples::U32(v) => v.iter().map(|x| *x as f32).collect(),
            };
            for (i, sample) in vals.iter().enumerate().take(n) {
                linear[i * 3 + ci] = *sample;
            }
        }
    }
    Ok(tonemap(&linear, w, h, 0.0))
}

pub fn encode_exr(s: &Surface) -> Result<Vec<u8>> {
    use exr::prelude::*;
    let w = s.width as usize;
    let h = s.height as usize;
    let mut rgb: Vec<(f32, f32, f32)> = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let c = s.get(x as u32, y as u32);
            rgb.push((
                solis_color::srgb_to_linear(c.r as f32 / 255.0),
                solis_color::srgb_to_linear(c.g as f32 / 255.0),
                solis_color::srgb_to_linear(c.b as f32 / 255.0),
            ));
        }
    }
    let image = Image::from_channels((w, h), SpecificChannels::rgb(|Vec2(x, y)| rgb[y * w + x]));
    let mut out = Cursor::new(Vec::new());
    image
        .write()
        .to_buffered(&mut out)
        .map_err(|e| SolisError::other(format!("exr encode: {e}")))?;
    Ok(out.into_inner())
}

/// Decode Radiance RGBE `.hdr` (uncompressed scanlines; RLE is unsupported).
pub fn decode_hdr(bytes: &[u8]) -> Result<Surface> {
    let text_end = bytes
        .windows(2)
        .position(|w| w == b"\n\n")
        .ok_or_else(|| SolisError::invalid("hdr header missing terminator"))?;
    let header = String::from_utf8_lossy(&bytes[..text_end]);
    if !header.starts_with("#?") {
        return Err(SolisError::invalid("not a Radiance HDR file"));
    }
    let rest = &bytes[text_end + 2..];
    let nl = rest
        .iter()
        .position(|b| *b == b'\n')
        .ok_or_else(|| SolisError::invalid("hdr dimensions missing"))?;
    let dim_line = String::from_utf8_lossy(&rest[..nl]);
    let mut parts = dim_line.split_whitespace();
    let _y = parts.next();
    let height: u32 = parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| SolisError::invalid("hdr height"))?;
    let _plus = parts.next();
    let width: u32 = parts
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| SolisError::invalid("hdr width"))?;
    let data = &rest[nl + 1..];
    let n = (width * height) as usize;
    if data.len() < n * 4 {
        return Err(SolisError::unsupported(
            "HDR RLE-compressed scanlines are not supported",
        ));
    }
    let mut linear = vec![0f32; n * 3];
    for i in 0..n {
        let (r, g, b, e) = (
            data[i * 4],
            data[i * 4 + 1],
            data[i * 4 + 2],
            data[i * 4 + 3],
        );
        if e == 0 {
            continue;
        }
        let f = 2f32.powi(e as i32 - 136);
        linear[i * 3] = r as f32 * f;
        linear[i * 3 + 1] = g as f32 * f;
        linear[i * 3 + 2] = b as f32 * f;
    }
    Ok(tonemap(&linear, width, height, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tonemap_mid_gray() {
        let lin = vec![0.18f32; 3 * 4];
        let s = tonemap(&lin, 2, 2, 0.0);
        let c = s.get(0, 0);
        assert!(c.r > 90 && c.r < 150, "r={}", c.r);
    }
}
