//! Color management for Solis.
//!
//! Provides exact sRGB transfer functions, CIE XYZ/Lab conversion, 3D LUT interpolation,
//! luminance-preserving blend helpers, and a simple but correct CMYK separation model.
//! Deliberately dependency-free so every application shares one tiny implementation.

pub mod blend;
pub mod cmyk;
pub mod lut;
pub mod space;

pub use blend::{blend_channel, blend_rgb, composite, BlendMode};
pub use solis_core::{Result, SolisError};
pub use space::*;

/// 8-bit RGBA color in the working (sRGB) space.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parse `#RRGGBB` or `#RRGGBBAA` (leading `#` optional).
    pub fn from_hex(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('#');
        let parse = |a: usize, b: usize| u8::from_str_radix(&s[a..b], 16).ok();
        match s.len() {
            6 => Some(Self::new(parse(0, 2)?, parse(2, 4)?, parse(4, 6)?, 255)),
            8 => Some(Self::new(
                parse(0, 2)?,
                parse(2, 4)?,
                parse(4, 6)?,
                parse(6, 8)?,
            )),
            _ => None,
        }
    }

    pub fn to_hex(&self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    pub fn from_f32(r: f32, g: f32, b: f32, a: f32) -> Self {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        Self::new(c(r), c(g), c(b), c(a))
    }

    pub fn to_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Self::new(
            mix(self.r, other.r),
            mix(self.g, other.g),
            mix(self.b, other.b),
            mix(self.a, other.a),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_roundtrip() {
        let c = Rgba8::from_hex("#3F8AC2").unwrap();
        assert_eq!(c, Rgba8::new(0x3F, 0x8A, 0xC2, 255));
        assert_eq!(c.to_hex(), "#3F8AC2");
    }
    #[test]
    fn srgb_linear_roundtrip() {
        for i in 0..=255u32 {
            let v = i as f32 / 255.0;
            let back = linear_to_srgb(srgb_to_linear(v));
            assert!((back - v).abs() < 0.001, "{} -> {}", v, back);
        }
    }
}
