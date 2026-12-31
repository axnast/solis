//! CMYK separation (device-independent, GCR-based naive separation).
//!
//! Solis ships a lightweight "Solis Print Proof" profile: an sRGB -> CMYK conversion with
//! configurable total-ink limit and black generation. This is documented as an approximation,
//! not a certified ICC press profile (see docs/limitations.md).

#[derive(Debug, Clone, Copy)]
pub struct CmykProfile {
    /// Total ink coverage limit, percent (typical coated stock: 300).
    pub total_ink_limit: f32,
    /// Black generation strength 0..1 (0 = no black, 1 = full GCR).
    pub black_generation: f32,
}

impl Default for CmykProfile {
    fn default() -> Self {
        Self {
            total_ink_limit: 300.0,
            black_generation: 0.9,
        }
    }
}

impl CmykProfile {
    /// Convert linear RGB (0..1) to CMYK (0..1 each).
    pub fn rgb_to_cmyk(&self, rgb: [f32; 3]) -> [f32; 4] {
        let r = rgb[0].clamp(0.0, 1.0);
        let g = rgb[1].clamp(0.0, 1.0);
        let b = rgb[2].clamp(0.0, 1.0);
        // Naive CMY then GCR: black ink replaces the neutral component of CMY
        // according to `black_generation` (0 = CMY only, 1 = full K replacement).
        let c0 = 1.0 - r;
        let m0 = 1.0 - g;
        let y0 = 1.0 - b;
        let k_neutral = c0.min(m0).min(y0);
        let k = (k_neutral * self.black_generation).clamp(0.0, 1.0);
        let c = (c0 - k).max(0.0);
        let m = (m0 - k).max(0.0);
        let y = (y0 - k).max(0.0);
        let mut out = [c, m, y, k];
        // Enforce total ink limit by scaling chromatic inks.
        let total = (out[0] + out[1] + out[2] + out[3]) * 100.0;
        if total > self.total_ink_limit && total > 0.0 {
            let scale = (self.total_ink_limit - out[3] * 100.0).max(0.0)
                / ((out[0] + out[1] + out[2]) * 100.0).max(1e-6);
            for v in out.iter_mut().take(3) {
                *v = (*v * scale).clamp(0.0, 1.0);
            }
        }
        out
    }

    /// Convert CMYK (0..1) back to linear RGB.
    pub fn cmyk_to_rgb(&self, cmyk: [f32; 4]) -> [f32; 3] {
        let k = cmyk[3];
        [
            (1.0 - cmyk[0]) * (1.0 - k),
            (1.0 - cmyk[1]) * (1.0 - k),
            (1.0 - cmyk[2]) * (1.0 - k),
        ]
    }
}

/// Rich-black helper: raises K for dark neutrals so output stays print-safe.
pub fn apply_rich_black(rgb: [f32; 3], profile: &CmykProfile) -> [f32; 4] {
    let mut cmyk = profile.rgb_to_cmyk(rgb);
    let lum = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    if lum < 0.06 {
        cmyk[3] = (cmyk[3] + 0.15).min(0.98);
    }
    cmyk
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn black_is_k_only() {
        let p = CmykProfile::default();
        let cmyk = p.rgb_to_cmyk([0.0, 0.0, 0.0]);
        assert!(cmyk[3] > 0.85, "k={}", cmyk[3]);
        assert!(
            cmyk[0] < 0.15 && cmyk[1] < 0.15 && cmyk[2] < 0.15,
            "{:?}",
            cmyk
        );
    }
    #[test]
    fn ink_limit_respected() {
        let p = CmykProfile {
            total_ink_limit: 240.0,
            black_generation: 0.8,
        };
        let cmyk = p.rgb_to_cmyk([0.1, 0.1, 0.12]);
        let total = (cmyk[0] + cmyk[1] + cmyk[2] + cmyk[3]) * 100.0;
        assert!(total <= 241.0, "total={total}");
    }
}
