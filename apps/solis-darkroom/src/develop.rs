//! Non-destructive develop settings for Solis Darkroom.
//!
//! A [`DevelopSettings`] blob is what the catalog stores per photo (and per virtual
//! copy). It is *never* destructive: the original file is only read, and every
//! "edit" is a set of numbers that is re-applied whenever a proof or an export is
//! rendered.
//!
//! The basic sliders are converted to [`solis_image::adjust::Adjustments`] so the
//! shared imaging engine does the heavy per-pixel work; the Darkroom-specific extras
//! (tone curve, split toning, HSL bands, sharpening, luminance noise reduction,
//! crop/straighten, post-crop vignette, grain) are applied around it.
//!
//! Everything in this module is pure model code: no egui, no window, fully unit
//! testable headless.

use solis_color::Rgba8;
use solis_geom::Rect;
use solis_image::adjust::{apply_curve_lut, curve_lut, Adjustments};
use solis_image::Surface;

/// A normalised crop rectangle in `0..1` image space.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Crop {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for Crop {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }
    }
}

impl Crop {
    /// Clamp the rectangle into the unit square, keeping a minimum size.
    pub fn clamped(&self) -> Crop {
        let min = 0.01f32;
        let mut x = self.x.clamp(0.0, 1.0 - min);
        let mut y = self.y.clamp(0.0, 1.0 - min);
        let mut w = self.w.clamp(min, 1.0 - x);
        let mut h = self.h.clamp(min, 1.0 - y);
        // Guard against NaN (serde input from a hand-edited catalog).
        if !x.is_finite() {
            x = 0.0;
        }
        if !y.is_finite() {
            y = 0.0;
        }
        if !w.is_finite() {
            w = 1.0;
        }
        if !h.is_finite() {
            h = 1.0;
        }
        Crop { x, y, w, h }
    }

    pub fn is_full(&self) -> bool {
        let c = self.clamped();
        c.x <= 1e-4 && c.y <= 1e-4 && c.w >= 1.0 - 1e-3 && c.h >= 1.0 - 1e-3
    }

    /// Pixel rectangle inside an `img_w × img_h` image (clamped to the image).
    pub fn pixel_rect(&self, img_w: u32, img_h: u32) -> Rect {
        let c = self.clamped();
        let iw = img_w.max(1) as f32;
        let ih = img_h.max(1) as f32;
        let x = (c.x * iw).floor().clamp(0.0, iw - 1.0);
        let y = (c.y * ih).floor().clamp(0.0, ih - 1.0);
        let w = (c.w * iw).round().clamp(1.0, iw - x);
        let h = (c.h * ih).round().clamp(1.0, ih - y);
        Rect::new(x, y, w, h)
    }

    /// Output pixel size after cropping.
    pub fn output_size(&self, img_w: u32, img_h: u32) -> (u32, u32) {
        let r = self.pixel_rect(img_w, img_h);
        (r.w.max(1.0) as u32, r.h.max(1.0) as u32)
    }

    /// The nine drag handles plus interior, expressed in normalised space.
    pub fn handle_at(&self, nx: f32, ny: f32, tol: f32) -> CropHandle {
        let c = self.clamped();
        let left = (nx - c.x).abs() <= tol;
        let right = (nx - (c.x + c.w)).abs() <= tol;
        let top = (ny - c.y).abs() <= tol;
        let bottom = (ny - (c.y + c.h)).abs() <= tol;
        let inside_x = nx >= c.x - tol && nx <= c.x + c.w + tol;
        let inside_y = ny >= c.y - tol && ny <= c.y + c.h + tol;
        if !(inside_x && inside_y) {
            return CropHandle::None;
        }
        match (left, right, top, bottom) {
            (true, _, true, _) => CropHandle::TopLeft,
            (_, true, true, _) => CropHandle::TopRight,
            (true, _, _, true) => CropHandle::BottomLeft,
            (_, true, _, true) => CropHandle::BottomRight,
            (true, _, _, _) => CropHandle::Left,
            (_, true, _, _) => CropHandle::Right,
            (_, _, true, _) => CropHandle::Top,
            (_, _, _, true) => CropHandle::Bottom,
            _ => CropHandle::Move,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropHandle {
    None,
    Move,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Minimum crop side, in normalised units.
pub const CROP_MIN: f32 = 0.02;

/// Apply a drag delta (in normalised image units) to a crop rectangle for `handle`.
///
/// Pure maths so the crop interaction is unit tested without an egui context.
pub fn drag_crop(start: Crop, handle: CropHandle, dx: f32, dy: f32) -> Crop {
    let c = start.clamped();
    let (mut x0, mut y0, mut x1, mut y1) = (c.x, c.y, c.x + c.w, c.y + c.h);
    match handle {
        CropHandle::None => return c,
        CropHandle::Move => {
            let nx = (c.x + dx).clamp(0.0, 1.0 - c.w);
            let ny = (c.y + dy).clamp(0.0, 1.0 - c.h);
            return Crop {
                x: nx,
                y: ny,
                w: c.w,
                h: c.h,
            };
        }
        CropHandle::Left => x0 = (x0 + dx).clamp(0.0, x1 - CROP_MIN),
        CropHandle::Right => x1 = (x1 + dx).clamp(x0 + CROP_MIN, 1.0),
        CropHandle::Top => y0 = (y0 + dy).clamp(0.0, y1 - CROP_MIN),
        CropHandle::Bottom => y1 = (y1 + dy).clamp(y0 + CROP_MIN, 1.0),
        CropHandle::TopLeft => {
            x0 = (x0 + dx).clamp(0.0, x1 - CROP_MIN);
            y0 = (y0 + dy).clamp(0.0, y1 - CROP_MIN);
        }
        CropHandle::TopRight => {
            x1 = (x1 + dx).clamp(x0 + CROP_MIN, 1.0);
            y0 = (y0 + dy).clamp(0.0, y1 - CROP_MIN);
        }
        CropHandle::BottomLeft => {
            x0 = (x0 + dx).clamp(0.0, x1 - CROP_MIN);
            y1 = (y1 + dy).clamp(y0 + CROP_MIN, 1.0);
        }
        CropHandle::BottomRight => {
            x1 = (x1 + dx).clamp(x0 + CROP_MIN, 1.0);
            y1 = (y1 + dy).clamp(y0 + CROP_MIN, 1.0);
        }
    }
    Crop {
        x: x0,
        y: y0,
        w: (x1 - x0).max(CROP_MIN),
        h: (y1 - y0).max(CROP_MIN),
    }
}

/// Aspect-ratio presets offered in crop mode (`None` = free).
pub const CROP_ASPECTS: [(&str, Option<f32>); 7] = [
    ("Free", None),
    ("Original", Some(0.0)),
    ("1:1", Some(1.0)),
    ("3:2", Some(1.5)),
    ("2:3", Some(2.0 / 3.0)),
    ("4:5", Some(0.8)),
    ("16:9", Some(16.0 / 9.0)),
];

/// Largest centred crop with the given width/height aspect inside an image.
pub fn crop_for_aspect(img_w: u32, img_h: u32, aspect: f32) -> Crop {
    let iw = img_w.max(1) as f32;
    let ih = img_h.max(1) as f32;
    let img_aspect = iw / ih;
    let (w, h) = if aspect >= img_aspect {
        // Width-limited: full width, shorter height.
        (1.0, (img_aspect / aspect).clamp(CROP_MIN, 1.0))
    } else {
        // Height-limited: full height, narrower width.
        ((aspect / img_aspect).clamp(CROP_MIN, 1.0), 1.0)
    };
    Crop {
        x: (1.0 - w) * 0.5,
        y: (1.0 - h) * 0.5,
        w,
        h,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SplitToning {
    /// Shadow tint hue in degrees (0..360).
    pub shadow_hue: f32,
    /// Shadow tint strength 0..100.
    pub shadow_saturation: f32,
    /// Highlight tint hue in degrees (0..360).
    pub highlight_hue: f32,
    /// Highlight tint strength 0..100.
    pub highlight_saturation: f32,
    /// -100..100, shifts the shadow/highlight crossover point.
    pub balance: f32,
}

impl Default for SplitToning {
    fn default() -> Self {
        Self {
            shadow_hue: 220.0,
            shadow_saturation: 0.0,
            highlight_hue: 45.0,
            highlight_saturation: 0.0,
            balance: 0.0,
        }
    }
}

impl SplitToning {
    pub fn is_identity(&self) -> bool {
        self.shadow_saturation.abs() < 1e-3 && self.highlight_saturation.abs() < 1e-3
    }
}

/// One HSL band: hue rotation (degrees), saturation and luminance in `-100..100`.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct HslBand {
    pub hue: f32,
    pub saturation: f32,
    pub luminance: f32,
}

impl HslBand {
    pub fn is_identity(&self) -> bool {
        self.hue.abs() < 1e-3 && self.saturation.abs() < 1e-3 && self.luminance.abs() < 1e-3
    }
}

/// Eight-band HSL, mirroring Lightroom's channel layout.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Hsl {
    pub red: HslBand,
    pub orange: HslBand,
    pub yellow: HslBand,
    pub green: HslBand,
    pub aqua: HslBand,
    pub blue: HslBand,
    pub purple: HslBand,
    pub magenta: HslBand,
}

/// Hue centres (degrees) for the eight bands.
pub const HSL_CENTERS: [f32; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 285.0, 320.0];
pub const HSL_NAMES: [&str; 8] = [
    "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta",
];

impl Hsl {
    pub fn bands(&self) -> [&HslBand; 8] {
        [
            &self.red,
            &self.orange,
            &self.yellow,
            &self.green,
            &self.aqua,
            &self.blue,
            &self.purple,
            &self.magenta,
        ]
    }

    pub fn bands_mut(&mut self) -> [&mut HslBand; 8] {
        [
            &mut self.red,
            &mut self.orange,
            &mut self.yellow,
            &mut self.green,
            &mut self.aqua,
            &mut self.blue,
            &mut self.purple,
            &mut self.magenta,
        ]
    }

    pub fn is_identity(&self) -> bool {
        self.bands().iter().all(|b| b.is_identity())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Sharpening {
    /// 0..150. 0 disables sharpening.
    pub amount: f32,
    /// 0.5..3.0, in pixels (feeds the unsharp radius).
    pub radius: f32,
    /// 0..100, fine-detail emphasis (stored; the shared engine uses a fixed radius).
    pub detail: f32,
    /// 0..100, edge masking strength (stored; not applied by the simple engine).
    pub masking: f32,
}

impl Default for Sharpening {
    fn default() -> Self {
        Self {
            amount: 0.0,
            radius: 1.0,
            detail: 25.0,
            masking: 0.0,
        }
    }
}

/// How noise reduction is applied. The shared engine has no learned denoiser, so
/// Darkroom uses median + light blur passes (see "Known limitations").
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum NoiseReductionMode {
    Off,
    Median,
    MedianPlusBlur,
}

/// Complete non-destructive develop state for one photo.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DevelopSettings {
    // --- Basic (mapped to `Adjustments`) ---
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    /// Whites -100..100 (extra pass, applied in the tone stage).
    pub whites: f32,
    /// Blacks -100..100 (extra pass).
    pub blacks: f32,
    pub temperature: f32,
    pub tint: f32,
    pub vibrance: f32,
    pub saturation: f32,
    pub clarity: f32,
    pub dehaze: f32,
    /// Hue rotation for the whole image (degrees).
    pub hue: f32,

    // --- Tone curve ---
    /// Control points in `0..1` space, sorted by x by the engine.
    pub tone_curve: Vec<[f32; 2]>,

    // --- Geometry ---
    pub crop: Crop,
    /// Straighten angle in degrees, -45..45 (needs a crop margin to be useful).
    pub straighten: f32,

    // --- Colour extras ---
    pub split_toning: SplitToning,
    pub hsl: Hsl,

    // --- Detail ---
    pub sharpening: Sharpening,
    /// Luminance noise reduction strength 0..100.
    pub noise_reduction: f32,
    /// Noise reduction detail preservation 0..100 (stored).
    pub noise_detail: f32,

    // --- Effects ---
    /// Post-crop vignette -100..100 (negative darkens corners).
    pub lens_vignette: f32,
    /// Film grain 0..100.
    pub grain: f32,
}

impl Default for DevelopSettings {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            temperature: 0.0,
            tint: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            hue: 0.0,
            tone_curve: vec![[0.0, 0.0], [1.0, 1.0]],
            crop: Crop::default(),
            straighten: 0.0,
            split_toning: SplitToning::default(),
            hsl: Hsl::default(),
            sharpening: Sharpening::default(),
            noise_reduction: 0.0,
            noise_detail: 50.0,
            lens_vignette: 0.0,
            grain: 0.0,
        }
    }
}

impl DevelopSettings {
    /// True when the settings would leave the image untouched.
    pub fn is_identity(&self) -> bool {
        let basic = self.exposure.abs() < 1e-4
            && self.contrast.abs() < 1e-4
            && self.highlights.abs() < 1e-4
            && self.shadows.abs() < 1e-4
            && self.whites.abs() < 1e-4
            && self.blacks.abs() < 1e-4
            && self.temperature.abs() < 1e-4
            && self.tint.abs() < 1e-4
            && self.vibrance.abs() < 1e-4
            && self.saturation.abs() < 1e-4
            && self.clarity.abs() < 1e-4
            && self.dehaze.abs() < 1e-4
            && self.hue.abs() < 1e-4;
        basic
            && self.is_linear_curve()
            && self.crop.is_full()
            && self.straighten.abs() < 1e-3
            && self.split_toning.is_identity()
            && self.hsl.is_identity()
            && self.sharpening.amount.abs() < 1e-3
            && self.noise_reduction.abs() < 1e-3
            && self.lens_vignette.abs() < 1e-4
            && self.grain.abs() < 1e-4
    }

    pub fn is_linear_curve(&self) -> bool {
        if self.tone_curve.len() != 2 {
            return false;
        }
        let a = self.tone_curve[0];
        let b = self.tone_curve[1];
        (a[0] - 0.0).abs() < 1e-3
            && (a[1] - 0.0).abs() < 1e-3
            && (b[0] - 1.0).abs() < 1e-3
            && (b[1] - 1.0).abs() < 1e-3
    }

    /// Reset everything (used by the "Reset" button).
    pub fn reset(&mut self) {
        *self = DevelopSettings::default();
    }

    /// Convert the basic sliders to the shared adjustment stack.
    ///
    /// `Adjustments` has no whites/blacks, no HSL and no split toning; those are
    /// applied by [`Self::apply`] around it.
    pub fn to_adjustments(&self) -> Adjustments {
        Adjustments {
            exposure: self.exposure,
            contrast: self.contrast,
            saturation: self.saturation,
            brightness: 0.0,
            temperature: self.temperature,
            tint: self.tint,
            highlights: self.highlights,
            shadows: self.shadows,
            vibrance: self.vibrance,
            clarity: self.clarity,
            hue: self.hue,
            dehaze: self.dehaze,
            sharpen: self.sharpening.amount,
            blur_radius: 0.0,
            vignette: self.lens_vignette,
            grain: self.grain,
            pixelate: 1,
        }
    }

    /// Which denoiser pass the current strength warrants.
    pub fn noise_mode(&self) -> NoiseReductionMode {
        if self.noise_reduction <= 0.5 {
            NoiseReductionMode::Off
        } else if self.noise_reduction < 60.0 {
            NoiseReductionMode::Median
        } else {
            NoiseReductionMode::MedianPlusBlur
        }
    }

    /// Apply the whole stack to a copy of `src`. Crop and straighten happen first so
    /// later passes only touch the visible frame (post-crop vignette, like Lightroom).
    pub fn apply(&self, src: &Surface) -> Surface {
        let mut out = self.crop_and_straighten(src);
        let adj = self.to_adjustments();
        if !adj.is_identity() {
            out = adj.apply(&out, None);
        }
        self.apply_tonal_extras(&mut out);
        self.apply_curve(&mut out);
        self.apply_split_toning(&mut out);
        self.apply_hsl(&mut out);
        self.apply_noise(&mut out);
        out
    }

    /// Crop and straighten. With a zero angle this is an exact pixel crop.
    pub fn crop_and_straighten(&self, src: &Surface) -> Surface {
        let crop = self.crop.clamped();
        let rect = crop.pixel_rect(src.width, src.height);
        if self.straighten.abs() < 1e-3 {
            return src.crop(rect);
        }
        let (ow, oh) = crop.output_size(src.width, src.height);
        let mut out = Surface::new(ow, oh);
        let angle = self.straighten.to_radians();
        let (sin, cos) = angle.sin_cos();
        let cx = rect.x + rect.w * 0.5;
        let cy = rect.y + rect.h * 0.5;
        for y in 0..oh {
            for x in 0..ow {
                let dx = x as f32 + 0.5 - ow as f32 * 0.5;
                let dy = y as f32 + 0.5 - oh as f32 * 0.5;
                // Inverse rotation: rotate the output frame by -angle.
                let sx = cx + dx * cos + dy * sin;
                let sy = cy - dx * sin + dy * cos;
                // Clamp to the source: straightening does not invent pixels (no
                // generative fill), it extends the edge sample. Documented limitation.
                let sx = sx.clamp(0.5, src.width.max(1) as f32 - 0.5);
                let sy = sy.clamp(0.5, src.height.max(1) as f32 - 0.5);
                let v = src.sample_bilinear(sx, sy);
                out.set(x, y, Rgba8::from_f32(v[0], v[1], v[2], v[3]));
            }
        }
        out
    }

    /// Whites / blacks - small, honest end-point lifts rather than a full tone map.
    fn apply_tonal_extras(&self, s: &mut Surface) {
        let w = self.whites / 100.0;
        let b = self.blacks / 100.0;
        if w.abs() < 1e-4 && b.abs() < 1e-4 {
            return;
        }
        for px in s.data.as_chunks_mut::<4>().0 {
            for c in 0..3 {
                let v = px[c] as f32 / 255.0;
                let mut out = v;
                if w.abs() > 1e-4 {
                    let mask = ((v - 0.5) * 2.0).clamp(0.0, 1.0);
                    out += w * mask * 0.30;
                }
                if b.abs() > 1e-4 {
                    let mask = ((0.5 - v) * 2.0).clamp(0.0, 1.0);
                    out += b * mask * 0.30;
                }
                px[c] = (out.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
    }

    /// Apply the tone curve (identity curve is a no-op).
    fn apply_curve(&self, s: &mut Surface) {
        if self.is_linear_curve() || self.tone_curve.len() < 2 {
            return;
        }
        let pts: Vec<(f32, f32)> = self
            .tone_curve
            .iter()
            .map(|p| (p[0].clamp(0.0, 1.0), p[1].clamp(0.0, 1.0)))
            .collect();
        let lut = curve_lut(&pts);
        apply_curve_lut(s, &lut);
    }

    /// Split toning: tint shadows toward one hue and highlights toward another.
    fn apply_split_toning(&self, s: &mut Surface) {
        let st = &self.split_toning;
        if st.is_identity() {
            return;
        }
        let (sr, sg, sb) = hue_to_rgb(st.shadow_hue);
        let (hr, hg, hb) = hue_to_rgb(st.highlight_hue);
        let ss = (st.shadow_saturation / 100.0).clamp(0.0, 1.0) * 0.5;
        let hs = (st.highlight_saturation / 100.0).clamp(0.0, 1.0) * 0.5;
        let pivot = (0.5 + st.balance / 400.0).clamp(0.05, 0.95);
        for px in s.data.as_chunks_mut::<4>().0 {
            let r = px[0] as f32 / 255.0;
            let g = px[1] as f32 / 255.0;
            let b = px[2] as f32 / 255.0;
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let shadow_w = ((pivot - lum) / pivot).clamp(0.0, 1.0) * ss;
            let high_w = ((lum - pivot) / (1.0 - pivot)).clamp(0.0, 1.0) * hs;
            // Blend toward the tint colour in the shadows and highlights separately.
            let nr = r + (sr - r) * shadow_w + (hr - r) * high_w;
            let ng = g + (sg - g) * shadow_w + (hg - g) * high_w;
            let nb = b + (sb - b) * shadow_w + (hb - b) * high_w;
            px[0] = (nr.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            px[1] = (ng.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            px[2] = (nb.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    }

    /// Eight-band HSL: hue rotation, saturation and luminance per colour family,
    /// blended by distance from the band centre so the result is smooth.
    fn apply_hsl(&self, s: &mut Surface) {
        if self.hsl.is_identity() {
            return;
        }
        let bands = self.hsl.bands();
        for px in s.data.as_chunks_mut::<4>().0 {
            let mut hsv = rgb_to_hsv(
                px[0] as f32 / 255.0,
                px[1] as f32 / 255.0,
                px[2] as f32 / 255.0,
            );
            if hsv.1 < 1e-4 {
                continue; // achromatic pixels have no hue to target
            }
            let mut hue_shift = 0.0;
            let mut sat_mul = 1.0;
            let mut lum_mul = 1.0;
            for (i, band) in bands.iter().enumerate() {
                if band.is_identity() {
                    continue;
                }
                let wgt = band_weight(hsv.0, HSL_CENTERS[i]);
                if wgt <= 0.0 {
                    continue;
                }
                hue_shift += band.hue * wgt;
                sat_mul *= 1.0 + (band.saturation / 100.0) * wgt;
                lum_mul *= 1.0 + (band.luminance / 100.0) * wgt;
            }
            hsv.0 = (hsv.0 + hue_shift).rem_euclid(360.0);
            hsv.1 = (hsv.1 * sat_mul).clamp(0.0, 1.0);
            hsv.2 = (hsv.2 * lum_mul).clamp(0.0, 1.0);
            let (r, g, b) = hsv_to_rgb(hsv);
            px[0] = (r * 255.0 + 0.5) as u8;
            px[1] = (g * 255.0 + 0.5) as u8;
            px[2] = (b * 255.0 + 0.5) as u8;
        }
    }

    fn apply_noise(&self, s: &mut Surface) {
        match self.noise_mode() {
            NoiseReductionMode::Off => {}
            NoiseReductionMode::Median => solis_image::filter::median3(s),
            NoiseReductionMode::MedianPlusBlur => {
                solis_image::filter::median3(s);
                solis_image::filter::gaussian_blur(s, 0.6 + self.noise_reduction / 200.0);
            }
        }
    }
}

/// How strongly a hue belongs to the band centred at `center` (1.0 at centre,
/// 0.0 at 40° away, wrapped around the colour wheel).
pub fn band_weight(hue: f32, center: f32) -> f32 {
    let mut d = (hue - center).abs() % 360.0;
    if d > 180.0 {
        d = 360.0 - d;
    }
    (1.0 - d / 40.0).clamp(0.0, 1.0)
}

/// Hue (degrees) to a fully saturated RGB triple.
pub fn hue_to_rgb(hue: f32) -> (f32, f32, f32) {
    let h = hue.rem_euclid(360.0);
    let c = 1.0f32;
    let x = 1.0 - ((h / 60.0) % 2.0 - 1.0).abs();
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (r, g, b)
}

/// RGB (0..1) to (hue degrees, saturation, value).
pub fn rgb_to_hsv(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d < 1e-6 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max < 1e-6 { 0.0 } else { d / max };
    (h.rem_euclid(360.0), s, max)
}

/// (hue degrees, saturation, value) to RGB in 0..1.
pub fn hsv_to_rgb((h, s, v): (f32, f32, f32)) -> (f32, f32, f32) {
    let h = h.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (r + m, g + m, b + m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> Surface {
        let mut s = Surface::new(w, h);
        for y in 0..h {
            for x in 0..w {
                s.set(
                    x,
                    y,
                    Rgba8::new(
                        (x * 255 / w.max(1)) as u8,
                        (y * 255 / h.max(1)) as u8,
                        120,
                        255,
                    ),
                );
            }
        }
        s
    }

    #[test]
    fn default_settings_are_identity() {
        let d = DevelopSettings::default();
        assert!(d.is_identity());
        assert!(d.to_adjustments().is_identity());
        let src = gradient(8, 6);
        let out = d.apply(&src);
        assert_eq!(
            out.data, src.data,
            "identity settings must not change pixels"
        );
        assert_eq!((out.width, out.height), (8, 6));
    }

    #[test]
    fn to_adjustments_maps_basic_sliders() {
        let d = DevelopSettings {
            exposure: 1.5,
            contrast: -20.0,
            vibrance: 33.0,
            lens_vignette: -40.0,
            grain: 12.0,
            ..Default::default()
        };
        let a = d.to_adjustments();
        assert_eq!(a.exposure, 1.5);
        assert_eq!(a.contrast, -20.0);
        assert_eq!(a.vibrance, 33.0);
        assert_eq!(a.vignette, -40.0);
        assert_eq!(a.grain, 12.0);
        assert_eq!(a.pixelate, 1);
    }

    #[test]
    fn exposure_and_saturation_have_expected_effect() {
        let src = Surface::filled(4, 4, Rgba8::new(100, 100, 100, 255));
        let bright = DevelopSettings {
            exposure: 1.0,
            ..Default::default()
        }
        .apply(&src);
        assert!(bright.get(1, 1).r > 130, "exposure +1 EV must brighten");

        let colorful = Surface::filled(4, 4, Rgba8::new(200, 60, 60, 255));
        let grey = DevelopSettings {
            saturation: -100.0,
            ..Default::default()
        }
        .apply(&colorful);
        let c = grey.get(0, 0);
        assert!(
            (c.r as i32 - c.g as i32).abs() < 4,
            "saturation -100 must be grey: {c:?}"
        );
    }

    #[test]
    fn tone_curve_darkens_midtones() {
        let src = Surface::filled(2, 2, Rgba8::new(128, 128, 128, 255));
        let d = DevelopSettings {
            tone_curve: vec![[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]],
            ..Default::default()
        };
        assert!(!d.is_identity());
        let out = d.apply(&src);
        assert!(
            out.get(0, 0).r < 110,
            "curve must pull 50% grey down, got {:?}",
            out.get(0, 0)
        );
    }

    #[test]
    fn curve_lut_build_is_used_for_linear_curve_check() {
        let d = DevelopSettings::default();
        assert!(d.is_linear_curve());
        let mut d2 = d.clone();
        d2.tone_curve = vec![[0.0, 0.1], [1.0, 1.0]];
        assert!(!d2.is_linear_curve());
    }

    #[test]
    fn split_toning_tints_shadows_blue() {
        let src = Surface::filled(4, 4, Rgba8::new(20, 20, 20, 255));
        let d = DevelopSettings {
            split_toning: SplitToning {
                shadow_hue: 220.0,
                shadow_saturation: 80.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let out = d.apply(&src);
        let c = out.get(0, 0);
        assert!(c.b > c.r, "shadow tint must push blue above red: {c:?}");
    }

    #[test]
    fn hsl_band_luminance_targets_only_red_pixels() {
        let mut s = Surface::new(2, 1);
        s.set(0, 0, Rgba8::new(220, 20, 20, 255)); // red
        s.set(1, 0, Rgba8::new(20, 20, 220, 255)); // blue
        let mut d = DevelopSettings::default();
        d.hsl.red.luminance = -80.0;
        let out = d.apply(&s);
        assert!(
            out.get(0, 0).r < 220,
            "red pixel must darken, got {:?}",
            out.get(0, 0)
        );
        assert_eq!(out.get(1, 0), s.get(1, 0), "blue pixel must be untouched");
    }

    #[test]
    fn crop_pixel_rect_and_output_size() {
        let c = Crop {
            x: 0.5,
            y: 0.5,
            w: 0.5,
            h: 0.5,
        };
        let r = c.pixel_rect(100, 80);
        assert_eq!((r.x, r.y, r.w, r.h), (50.0, 40.0, 50.0, 40.0));
        assert_eq!(c.output_size(100, 80), (50, 40));
        assert!(!c.is_full());
        assert!(Crop::default().is_full());
        assert_eq!(Crop::default().output_size(97, 61), (97, 61));
    }

    #[test]
    fn crop_clamps_out_of_range_input() {
        let c = Crop {
            x: 0.9,
            y: -3.0,
            w: 5.0,
            h: f32::NAN,
        };
        let c = c.clamped();
        assert!((c.x + c.w) <= 1.0 + 1e-5);
        assert!(c.y >= 0.0);
        assert!(c.w >= 0.01 && c.h >= 0.01);
        let r = c.pixel_rect(10, 10);
        assert!(r.x + r.w <= 10.0 + 1e-3);
    }

    #[test]
    fn crop_is_applied_to_pixels() {
        let mut s = Surface::new(4, 4);
        for y in 0..4 {
            for x in 0..4 {
                s.set(x, y, Rgba8::new((x * 10) as u8, (y * 10) as u8, 0, 255));
            }
        }
        let d = DevelopSettings {
            crop: Crop {
                x: 0.5,
                y: 0.5,
                w: 0.5,
                h: 0.5,
            },
            ..Default::default()
        };
        let out = d.apply(&s);
        assert_eq!((out.width, out.height), (2, 2));
        assert_eq!(out.get(0, 0), s.get(2, 2));
        assert_eq!(out.get(1, 1), s.get(3, 3));
    }

    #[test]
    fn zero_straighten_matches_plain_crop() {
        let src = gradient(20, 10);
        let d = DevelopSettings {
            crop: Crop {
                x: 0.1,
                y: 0.2,
                w: 0.5,
                h: 0.6,
            },
            straighten: 0.0,
            ..Default::default()
        };
        let out = d.crop_and_straighten(&src);
        let direct = src.crop(d.crop.pixel_rect(src.width, src.height));
        assert_eq!(out.data, direct.data);
    }

    #[test]
    fn straighten_keeps_output_size_and_changes_pixels() {
        let src = gradient(40, 30);
        let d = DevelopSettings {
            crop: Crop {
                x: 0.1,
                y: 0.1,
                w: 0.8,
                h: 0.8,
            },
            straighten: 5.0,
            ..Default::default()
        };
        let out = d.crop_and_straighten(&src);
        assert_eq!(out.width as usize, 32);
        assert_eq!(out.height as usize, 24);
        let plain = DevelopSettings {
            crop: d.crop,
            ..Default::default()
        }
        .crop_and_straighten(&src);
        assert_ne!(out.data, plain.data, "straighten must change the sampling");
    }

    #[test]
    fn black_and_white_settings_desaturate() {
        let src = Surface::filled(2, 2, Rgba8::new(180, 40, 90, 255));
        let d = DevelopSettings {
            saturation: -100.0,
            ..Default::default()
        };
        let out = d.apply(&src);
        let c = out.get(0, 0);
        assert!((c.r as i32 - c.b as i32).abs() < 4);
    }

    #[test]
    fn noise_mode_thresholds() {
        let mut d = DevelopSettings::default();
        assert_eq!(d.noise_mode(), NoiseReductionMode::Off);
        d.noise_reduction = 30.0;
        assert_eq!(d.noise_mode(), NoiseReductionMode::Median);
        d.noise_reduction = 90.0;
        assert_eq!(d.noise_mode(), NoiseReductionMode::MedianPlusBlur);
    }

    #[test]
    fn hsv_roundtrip_is_stable() {
        for (r, g, b) in [(1.0f32, 0.0f32, 0.0f32), (0.2, 0.5, 0.9), (0.5, 0.5, 0.5)] {
            let hsv = rgb_to_hsv(r, g, b);
            let (r2, g2, b2) = hsv_to_rgb(hsv);
            assert!(
                (r - r2).abs() < 1e-3 && (g - g2).abs() < 1e-3 && (b - b2).abs() < 1e-3,
                "{r},{g},{b} -> {hsv:?}"
            );
        }
    }

    #[test]
    fn crop_handle_hit_testing() {
        let c = Crop {
            x: 0.2,
            y: 0.2,
            w: 0.6,
            h: 0.6,
        };
        assert_eq!(c.handle_at(0.2, 0.2, 0.01), CropHandle::TopLeft);
        assert_eq!(c.handle_at(0.5, 0.5, 0.01), CropHandle::Move);
        assert_eq!(c.handle_at(0.05, 0.05, 0.01), CropHandle::None);
        assert_eq!(c.handle_at(0.8, 0.5, 0.01), CropHandle::Right);
    }

    #[test]
    fn drag_crop_moves_and_resizes_within_bounds() {
        let start = Crop {
            x: 0.2,
            y: 0.2,
            w: 0.5,
            h: 0.5,
        };
        // Move is clamped so the rectangle never leaves the image.
        let moved = drag_crop(start, CropHandle::Move, 0.9, -0.9);
        assert!((moved.x - 0.5).abs() < 1e-5);
        assert!((moved.y - 0.0).abs() < 1e-5);
        assert!((moved.w - 0.5).abs() < 1e-5 && (moved.h - 0.5).abs() < 1e-5);

        // Dragging the right edge past the left edge stops at the minimum width.
        let shrunk = drag_crop(start, CropHandle::Right, -5.0, 0.0);
        assert!((shrunk.w - CROP_MIN).abs() < 1e-5, "width {}", shrunk.w);
        assert!((shrunk.x - 0.2).abs() < 1e-5);

        // Corner drag grows the rectangle but stays inside the unit square.
        let grown = drag_crop(start, CropHandle::BottomRight, 0.9, 0.9);
        assert!((grown.x + grown.w - 1.0).abs() < 1e-5);
        assert!((grown.y + grown.h - 1.0).abs() < 1e-5);

        // Top-left corner respects both bounds.
        let tl = drag_crop(start, CropHandle::TopLeft, -0.5, -0.5);
        assert!((tl.x - 0.0).abs() < 1e-5 && (tl.y - 0.0).abs() < 1e-5);
        assert!((tl.x + tl.w - 0.7).abs() < 1e-5);
    }

    #[test]
    fn aspect_crops_are_centred_and_keep_ratio() {
        // 16:9 inside a 3:2 image: width-limited, shorter height.
        let c = crop_for_aspect(3000, 2000, 16.0 / 9.0);
        assert!((c.w - 1.0).abs() < 1e-5);
        assert!((c.h - (1.5 / (16.0 / 9.0))).abs() < 1e-4);
        assert!((c.x - 0.0).abs() < 1e-5);
        assert!((c.y - (1.0 - c.h) / 2.0).abs() < 1e-5);
        let (ow, oh) = c.output_size(3000, 2000);
        assert_eq!((ow, oh), (3000, 1688));

        // 4:5 inside a 3:2 image: height-limited, narrower width (1600 px of 3000).
        let c = crop_for_aspect(3000, 2000, 0.8);
        assert!((c.h - 1.0).abs() < 1e-5);
        assert!((c.w - 0.8 / 1.5).abs() < 1e-4, "w = {}", c.w);
        assert_eq!(c.output_size(3000, 2000), (1600, 2000));
        assert!((c.x - (1.0 - c.w) / 2.0).abs() < 1e-5);

        // A 1:1 crop of a square image is the whole image.
        let sq = crop_for_aspect(500, 500, 1.0);
        assert!(sq.is_full());
    }
}
