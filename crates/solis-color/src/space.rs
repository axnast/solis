//! Transfer functions and color space conversions.

/// sRGB EOTF (encoded value -> linear light), per IEC 61966-2-1.
pub fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// sRGB OETF (linear light -> encoded value).
pub fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Precomputed 4096-entry sRGB->linear table for fast per-pixel work.
pub fn srgb_lut() -> &'static [f32; 4096] {
    use std::sync::OnceLock;
    static LUT: OnceLock<[f32; 4096]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut t = [0.0f32; 4096];
        for (i, slot) in t.iter_mut().enumerate() {
            *slot = srgb_to_linear(i as f32 / 4095.0);
        }
        t
    })
}

/// Linear RGB (Rec.709 primaries) to CIE XYZ (D65).
pub fn linear_to_xyz(rgb: [f32; 3]) -> [f32; 3] {
    [
        0.412_456_4 * rgb[0] + 0.357_576_1 * rgb[1] + 0.180_437_5 * rgb[2],
        0.212_672_9 * rgb[0] + 0.715_152_2 * rgb[1] + 0.072_175_0 * rgb[2],
        0.019_333_9 * rgb[0] + 0.119_192_0 * rgb[1] + 0.950_304_1 * rgb[2],
    ]
}

pub fn xyz_to_linear(xyz: [f32; 3]) -> [f32; 3] {
    [
        3.240_454_2 * xyz[0] - 1.537_138_5 * xyz[1] - 0.498_531_4 * xyz[2],
        -0.969_266_0 * xyz[0] + 1.876_010_8 * xyz[1] + 0.041_556_0 * xyz[2],
        0.055_643_4 * xyz[0] - 0.204_025_9 * xyz[1] + 1.057_225_2 * xyz[2],
    ]
}

const WHITE_D65: [f32; 3] = [0.950_47, 1.0, 1.088_83];

pub fn xyz_to_lab(xyz: [f32; 3]) -> [f32; 3] {
    let f = |t: f32| {
        if t > 0.008_856_452 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let fx = f(xyz[0] / WHITE_D65[0]);
    let fy = f(xyz[1] / WHITE_D65[1]);
    let fz = f(xyz[2] / WHITE_D65[2]);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

pub fn lab_to_xyz(lab: [f32; 3]) -> [f32; 3] {
    let fy = (lab[0] + 16.0) / 116.0;
    let fx = fy + lab[1] / 500.0;
    let fz = fy - lab[2] / 200.0;
    let g = |t: f32| {
        if t > 0.206_893_1 {
            t * t * t
        } else {
            (t - 16.0 / 116.0) / 7.787
        }
    };
    [
        g(fx) * WHITE_D65[0],
        g(fy) * WHITE_D65[1],
        g(fz) * WHITE_D65[2],
    ]
}

pub fn srgb_to_lab(rgb: [f32; 3]) -> [f32; 3] {
    let lin = [
        srgb_to_linear(rgb[0]),
        srgb_to_linear(rgb[1]),
        srgb_to_linear(rgb[2]),
    ];
    xyz_to_lab(linear_to_xyz(lin))
}

pub fn lab_to_srgb(lab: [f32; 3]) -> [f32; 3] {
    let xyz = lab_to_xyz(lab);
    let lin = xyz_to_linear(xyz);
    [
        linear_to_srgb(lin[0].max(0.0)),
        linear_to_srgb(lin[1].max(0.0)),
        linear_to_srgb(lin[2].max(0.0)),
    ]
}

/// CIEDE2000 color difference (used by color pickers and proofing checks).
pub fn delta_e_2000(lab1: [f32; 3], lab2: [f32; 3]) -> f32 {
    let (l1, a1, b1) = (lab1[0], lab1[1], lab1[2]);
    let (l2, a2, b2) = (lab2[0], lab2[1], lab2[2]);
    let c1 = (a1 * a1 + b1 * b1).sqrt();
    let c2 = (a2 * a2 + b2 * b2).sqrt();
    let cbar = (c1 + c2) / 2.0;
    let g = 0.5 * (1.0 - (cbar.powi(7) / (cbar.powi(7) + 25f32.powi(7))).sqrt());
    let a1p = (1.0 + g) * a1;
    let a2p = (1.0 + g) * a2;
    let c1p = (a1p * a1p + b1 * b1).sqrt();
    let c2p = (a2p * a2p + b2 * b2).sqrt();
    let h1p = b1.atan2(a1p).to_degrees().rem_euclid(360.0);
    let h2p = b2.atan2(a2p).to_degrees().rem_euclid(360.0);
    let dl = l2 - l1;
    let dc = c2p - c1p;
    let dhp = if c1p * c2p == 0.0 {
        0.0
    } else {
        let mut d = h2p - h1p;
        if d > 180.0 {
            d -= 360.0;
        } else if d < -180.0 {
            d += 360.0;
        }
        d
    };
    let dh = 2.0 * (c1p * c2p).sqrt() * (dhp.to_radians() / 2.0).sin();
    let lbar = (l1 + l2) / 2.0;
    let cbarp = (c1p + c2p) / 2.0;
    let hbarp = if c1p * c2p == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= 180.0 {
        (h1p + h2p) / 2.0
    } else if h1p + h2p < 360.0 {
        (h1p + h2p + 360.0) / 2.0
    } else {
        (h1p + h2p - 360.0) / 2.0
    };
    let t = 1.0 - 0.17 * (hbarp - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hbarp.to_radians()).cos()
        + 0.32 * (3.0 * hbarp.to_radians() + 6.0f32.to_radians()).cos()
        - 0.20 * (4.0 * hbarp.to_radians() - 63.0f32.to_radians()).cos();
    let dtheta = 30.0 * (-((hbarp - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * (cbarp.powi(7) / (cbarp.powi(7) + 25f32.powi(7))).sqrt();
    let sl = 1.0 + (0.015 * (lbar - 50.0).powi(2)) / (20.0 + (lbar - 50.0).powi(2)).sqrt();
    let sc = 1.0 + 0.045 * cbarp;
    let sh = 1.0 + 0.015 * cbarp * t;
    let rt = -rc * (2.0 * dtheta.to_radians()).sin();
    let (tl, tc, th) = (dl / sl, dc / sc, dh / sh);
    (tl * tl + tc * tc + th * th + rt * tc * th).sqrt()
}

/// Relative luminance (WCAG) from encoded sRGB.
pub fn relative_luminance(rgb8: [u8; 3]) -> f32 {
    let lin = |v: u8| srgb_to_linear(v as f32 / 255.0);
    0.2126 * lin(rgb8[0]) + 0.7152 * lin(rgb8[1]) + 0.0722 * lin(rgb8[2])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn white_is_l100() {
        let lab = srgb_to_lab([1.0, 1.0, 1.0]);
        assert!((lab[0] - 100.0).abs() < 0.5, "{:?}", lab);
    }
    #[test]
    fn lab_roundtrip() {
        let c = [0.2, 0.6, 0.9];
        let back = lab_to_srgb(srgb_to_lab(c));
        for i in 0..3 {
            assert!((back[i] - c[i]).abs() < 0.01);
        }
    }
    #[test]
    fn delta_e_identical() {
        assert!(delta_e_2000([50.0, 10.0, -10.0], [50.0, 10.0, -10.0]) < 1e-3);
    }
}
