//! Separable blend modes operating on straight (non-premultiplied) f32 RGBA.

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Add,
    Subtract,
    Divide,
}

impl BlendMode {
    pub const ALL: [BlendMode; 19] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
        BlendMode::Add,
        BlendMode::Subtract,
        BlendMode::Divide,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Multiply",
            BlendMode::Screen => "Screen",
            BlendMode::Overlay => "Overlay",
            BlendMode::Darken => "Darken",
            BlendMode::Lighten => "Lighten",
            BlendMode::ColorDodge => "Color Dodge",
            BlendMode::ColorBurn => "Color Burn",
            BlendMode::HardLight => "Hard Light",
            BlendMode::SoftLight => "Soft Light",
            BlendMode::Difference => "Difference",
            BlendMode::Exclusion => "Exclusion",
            BlendMode::Hue => "Hue",
            BlendMode::Saturation => "Saturation",
            BlendMode::Color => "Color",
            BlendMode::Luminosity => "Luminosity",
            BlendMode::Add => "Linear Add",
            BlendMode::Subtract => "Linear Subtract",
            BlendMode::Divide => "Divide",
        }
    }
}

/// Blend one channel pair (W3C compositing formulas).
pub fn blend_channel(mode: BlendMode, backdrop: f32, source: f32) -> f32 {
    match mode {
        BlendMode::Normal => source,
        BlendMode::Multiply => backdrop * source,
        BlendMode::Screen => 1.0 - (1.0 - backdrop) * (1.0 - source),
        BlendMode::Overlay => {
            if backdrop <= 0.5 {
                2.0 * backdrop * source
            } else {
                1.0 - 2.0 * (1.0 - backdrop) * (1.0 - source)
            }
        }
        BlendMode::Darken => backdrop.min(source),
        BlendMode::Lighten => backdrop.max(source),
        BlendMode::ColorDodge => {
            if backdrop <= 0.0 {
                0.0
            } else if source >= 1.0 {
                1.0
            } else {
                (backdrop / (1.0 - source)).min(1.0)
            }
        }
        BlendMode::ColorBurn => {
            if backdrop >= 1.0 {
                1.0
            } else if source <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - backdrop) / source).min(1.0)
            }
        }
        BlendMode::HardLight => blend_channel(BlendMode::Overlay, source, backdrop),
        BlendMode::SoftLight => {
            let d = if backdrop <= 0.25 {
                ((16.0 * backdrop - 12.0) * backdrop + 4.0) * backdrop
            } else {
                backdrop.sqrt()
            };
            if source <= 0.5 {
                backdrop - (1.0 - 2.0 * source) * backdrop * (1.0 - backdrop)
            } else {
                backdrop + (2.0 * source - 1.0) * (d - backdrop)
            }
        }
        BlendMode::Difference => (backdrop - source).abs(),
        BlendMode::Exclusion => backdrop + source - 2.0 * backdrop * source,
        BlendMode::Add => (backdrop + source).min(1.0),
        BlendMode::Subtract => (backdrop - source).max(0.0),
        BlendMode::Divide => {
            if source <= 0.0 {
                1.0
            } else {
                (backdrop / source).min(1.0)
            }
        }
        // Non-separable modes handled by `blend_rgb`.
        BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity => source,
    }
}

fn lum(rgb: [f32; 3]) -> f32 {
    0.3 * rgb[0] + 0.59 * rgb[1] + 0.11 * rgb[2]
}

fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    if n < 0.0 {
        for v in out.iter_mut() {
            *v = l + (*v - l) * l / (l - n).max(1e-6);
        }
    }
    if x > 1.0 {
        for v in out.iter_mut() {
            *v = l + (*v - l) * (1.0 - l) / (x - l).max(1e-6);
        }
    }
    out
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&a, &b| c[a].partial_cmp(&c[b]).unwrap_or(std::cmp::Ordering::Equal));
    let (i, j, k) = (idx[0], idx[1], idx[2]);
    let mut out = [0.0f32; 3];
    if c[k] > c[i] {
        out[j] = (c[j] - c[i]) / (c[k] - c[i]) * s;
        out[k] = s;
    } else {
        out[j] = 0.0;
        out[k] = 0.0;
    }
    out[i] = 0.0;
    out
}

/// Blend a backdrop/source RGB triple with full separability handling.
pub fn blend_rgb(mode: BlendMode, backdrop: [f32; 3], source: [f32; 3]) -> [f32; 3] {
    match mode {
        BlendMode::Hue => set_lum(set_sat(source, sat(backdrop)), lum(backdrop)),
        BlendMode::Saturation => set_lum(set_sat(backdrop, sat(source)), lum(backdrop)),
        BlendMode::Color => set_lum(source, lum(backdrop)),
        BlendMode::Luminosity => set_lum(backdrop, lum(source)),
        _ => [
            blend_channel(mode, backdrop[0], source[0]),
            blend_channel(mode, backdrop[1], source[1]),
            blend_channel(mode, backdrop[2], source[2]),
        ],
    }
}

/// Composite `source` over `backdrop` (both straight alpha, f32 RGBA).
pub fn composite(mode: BlendMode, backdrop: [f32; 4], source: [f32; 4], opacity: f32) -> [f32; 4] {
    let sa = (source[3] * opacity).clamp(0.0, 1.0);
    let ba = backdrop[3];
    if mode == BlendMode::Normal {
        let oa = sa + ba * (1.0 - sa);
        if oa <= 1e-6 {
            return [0.0, 0.0, 0.0, 0.0];
        }
        let mut out = [0.0f32; 4];
        for i in 0..3 {
            out[i] = (source[i] * sa + backdrop[i] * ba * (1.0 - sa)) / oa;
        }
        out[3] = oa;
        return out;
    }
    let blended = blend_rgb(
        mode,
        [backdrop[0], backdrop[1], backdrop[2]],
        [source[0], source[1], source[2]],
    );
    let oa = sa + ba * (1.0 - sa);
    if oa <= 1e-6 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let mut out = [0.0f32; 4];
    for i in 0..3 {
        // W3C: Co = (1 - ab) * as * Cs + ab * as * B(Cb, Cs) + (1 - as) * ab * Cb
        let cs = source[i] * sa * (1.0 - ba) + blended[i] * sa * ba + backdrop[i] * ba * (1.0 - sa);
        out[i] = cs / oa;
    }
    out[3] = oa;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiply_darkens() {
        let v = blend_channel(BlendMode::Multiply, 0.5, 0.5);
        assert!((v - 0.25).abs() < 1e-6);
    }
    #[test]
    fn opaque_normal_replace() {
        let out = composite(
            BlendMode::Normal,
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            1.0,
        );
        assert!((out[2] - 1.0).abs() < 1e-6 && out[3] == 1.0);
    }
    #[test]
    fn luminosity_takes_source_luma() {
        // W3C Luminosity: result takes the backdrop's colour with the source's luminance.
        let b = [0.2, 0.2, 0.2];
        let s = [1.0, 0.0, 0.0];
        let out = blend_rgb(BlendMode::Luminosity, b, s);
        assert!((lum(out) - lum(s)).abs() < 0.02, "out={:?}", out);
    }
}
