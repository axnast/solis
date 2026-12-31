//! Brushes: procedural tips, stamping, pressure, hardness, spacing and eraser mode.

use crate::surface::Surface;
use solis_color::{composite, BlendMode, Rgba8};
use solis_geom::Point;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BrushTip {
    Round,
    Square,
    Diamond,
    Calligraphy,
    Airbrush,
    Splatter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BrushMode {
    Paint,
    Erase,
    Smudge,
    Clone,
    Heal,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Brush {
    pub name: String,
    pub tip: BrushTip,
    pub size: f32,
    pub hardness: f32,
    pub spacing: f32,
    pub opacity: f32,
    pub flow: f32,
    pub angle_deg: f32,
    pub roundness: f32,
    pub jitter: f32,
    pub scatter: f32,
    pub mode: BrushMode,
}

impl Default for Brush {
    fn default() -> Self {
        Self {
            name: "Round Soft".into(),
            tip: BrushTip::Round,
            size: 24.0,
            hardness: 0.6,
            spacing: 0.25,
            opacity: 1.0,
            flow: 1.0,
            angle_deg: 0.0,
            roundness: 1.0,
            jitter: 0.0,
            scatter: 0.0,
            mode: BrushMode::Paint,
        }
    }
}

/// Built-in preset library (available offline).
pub fn builtin_presets() -> Vec<Brush> {
    vec![
        Brush {
            name: "Hard Round".into(),
            tip: BrushTip::Round,
            size: 12.0,
            hardness: 1.0,
            spacing: 0.15,
            ..Default::default()
        },
        Brush {
            name: "Soft Round".into(),
            tip: BrushTip::Round,
            size: 48.0,
            hardness: 0.1,
            spacing: 0.2,
            flow: 0.7,
            ..Default::default()
        },
        Brush {
            name: "Airbrush".into(),
            tip: BrushTip::Airbrush,
            size: 80.0,
            hardness: 0.0,
            spacing: 0.08,
            flow: 0.25,
            ..Default::default()
        },
        Brush {
            name: "Calligraphy".into(),
            tip: BrushTip::Calligraphy,
            size: 20.0,
            hardness: 0.9,
            angle_deg: 35.0,
            roundness: 0.25,
            spacing: 0.1,
            ..Default::default()
        },
        Brush {
            name: "Splatter".into(),
            tip: BrushTip::Splatter,
            size: 60.0,
            hardness: 0.5,
            scatter: 0.6,
            spacing: 0.3,
            jitter: 0.5,
            ..Default::default()
        },
        Brush {
            name: "Square Block".into(),
            tip: BrushTip::Square,
            size: 30.0,
            hardness: 1.0,
            spacing: 0.2,
            ..Default::default()
        },
        Brush {
            name: "Diamond".into(),
            tip: BrushTip::Diamond,
            size: 24.0,
            hardness: 0.9,
            spacing: 0.2,
            ..Default::default()
        },
        Brush {
            name: "Pencil".into(),
            tip: BrushTip::Round,
            size: 2.0,
            hardness: 1.0,
            spacing: 0.05,
            flow: 0.9,
            ..Default::default()
        },
        Brush {
            name: "Eraser".into(),
            tip: BrushTip::Round,
            size: 32.0,
            hardness: 0.8,
            spacing: 0.15,
            mode: BrushMode::Erase,
            ..Default::default()
        },
        Brush {
            name: "Soft Eraser".into(),
            tip: BrushTip::Round,
            size: 64.0,
            hardness: 0.2,
            spacing: 0.15,
            mode: BrushMode::Erase,
            flow: 0.8,
            ..Default::default()
        },
    ]
}

/// Deterministic hash-based pseudo-random in [0,1).
fn rand01(seed: u32) -> f32 {
    let mut h = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    h = (h ^ (h >> 15)).wrapping_mul(2_246_822_519);
    h ^= h >> 13;
    h as f32 / u32::MAX as f32
}

impl Brush {
    /// Stamp a single dab at `center` onto `target` (compositing).
    pub fn stamp(
        &self,
        target: &mut Surface,
        center: Point,
        color: Rgba8,
        pressure: f32,
        seed: u32,
    ) {
        let radius = (self.size * 0.5 * pressure.max(0.05)).max(0.5);
        let rad = self.angle_deg.to_radians();
        let (sin_a, cos_a) = rad.sin_cos();
        let roundness = self.roundness.clamp(0.05, 1.0);
        let x0 = (center.x - radius * 1.5).floor() as i32;
        let x1 = (center.x + radius * 1.5).ceil() as i32;
        let y0 = (center.y - radius * 1.5).floor() as i32;
        let y1 = (center.y + radius * 1.5).ceil() as i32;
        for py in y0..=y1 {
            for px in x0..=x1 {
                if !target.in_bounds(px, py) {
                    continue;
                }
                let dx = px as f32 + 0.5 - center.x;
                let dy = py as f32 + 0.5 - center.y;
                // Rotate into brush space
                let rx = dx * cos_a + dy * sin_a;
                let ry = (-dx * sin_a + dy * cos_a) / roundness;
                let dist = match self.tip {
                    BrushTip::Square | BrushTip::Calligraphy => rx.abs().max(ry.abs()) / radius,
                    BrushTip::Diamond => (rx.abs() + ry.abs()) / radius,
                    _ => (rx * rx + ry * ry).sqrt() / radius,
                };
                if dist > 1.0 {
                    continue;
                }
                let coverage = match self.tip {
                    BrushTip::Airbrush => {
                        let f = 1.0 - dist;
                        f * f
                    }
                    BrushTip::Splatter => {
                        let noise = rand01(
                            seed ^ (px as u32).wrapping_mul(73_856_093)
                                ^ (py as u32).wrapping_mul(19_349_663),
                        );
                        if noise > 0.35 + self.scatter * 0.3 {
                            0.0
                        } else {
                            1.0 - dist
                        }
                    }
                    _ => {
                        if dist <= self.hardness {
                            1.0
                        } else {
                            let t = (1.0 - dist) / (1.0 - self.hardness).max(1e-3);
                            t.clamp(0.0, 1.0)
                        }
                    }
                };
                let alpha = coverage * self.flow * pressure.max(0.05);
                if alpha <= 0.001 {
                    continue;
                }
                let dst = target.get(px as u32, py as u32);
                let out = match self.mode {
                    BrushMode::Erase => {
                        let a = (dst.a as f32 * (1.0 - alpha * self.opacity)).clamp(0.0, 255.0);
                        Rgba8::new(dst.r, dst.g, dst.b, a as u8)
                    }
                    _ => {
                        let o = composite(
                            BlendMode::Normal,
                            dst.to_f32(),
                            color.to_f32(),
                            alpha * self.opacity,
                        );
                        Rgba8::from_f32(o[0], o[1], o[2], o[3])
                    }
                };
                target.set(px as u32, py as u32, out);
            }
        }
    }

    /// Stroke a segment from `a` to `b` with linear pressure interpolation.
    pub fn stroke_segment(
        &self,
        target: &mut Surface,
        a: Point,
        b: Point,
        color: Rgba8,
        p_a: f32,
        p_b: f32,
        seed: u32,
    ) {
        let dist = a.dist(b);
        let step = (self.size * self.spacing.max(0.02)).max(0.5);
        let steps = ((dist / step).ceil() as u32).max(1);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let mut p = a.lerp(b, t);
            if self.scatter > 0.0 {
                let r = rand01(seed.wrapping_add(i * 7_919));
                let ang = rand01(seed.wrapping_add(i * 104_729)) * std::f32::consts::TAU;
                p = Point::new(
                    p.x + ang.cos() * r * self.size * self.scatter,
                    p.y + ang.sin() * r * self.size * self.scatter,
                );
            }
            let pressure = p_a + (p_b - p_a) * t;
            self.stamp(target, p, color, pressure, seed.wrapping_add(i * 31));
        }
    }
}

/// Brush preset file format (JSON) — stores user-defined custom brushes offline.
pub fn save_brushes(path: &std::path::Path, brushes: &[Brush]) -> solis_core::Result<()> {
    let data = serde_json::to_vec_pretty(brushes)?;
    solis_core::error::write_file_atomic(path, &data)
}

pub fn load_brushes(path: &std::path::Path) -> solis_core::Result<Vec<Brush>> {
    let bytes = solis_core::error::read_file(path)?;
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_paints_center() {
        let mut s = Surface::new(32, 32);
        let b = Brush {
            size: 10.0,
            hardness: 1.0,
            ..Default::default()
        };
        b.stamp(
            &mut s,
            Point::new(16.0, 16.0),
            Rgba8::new(255, 0, 0, 255),
            1.0,
            1,
        );
        assert!(s.get(16, 16).a > 200);
        assert_eq!(s.get(0, 0).a, 0);
    }

    #[test]
    fn erase_reduces_alpha() {
        let mut s = Surface::filled(32, 32, Rgba8::new(255, 0, 0, 255));
        let b = Brush {
            size: 12.0,
            hardness: 1.0,
            mode: BrushMode::Erase,
            ..Default::default()
        };
        b.stamp(&mut s, Point::new(16.0, 16.0), Rgba8::BLACK, 1.0, 1);
        assert!(s.get(16, 16).a < 10);
    }

    #[test]
    fn stroke_draws_line() {
        let mut s = Surface::new(64, 64);
        let b = Brush {
            size: 4.0,
            hardness: 1.0,
            ..Default::default()
        };
        b.stroke_segment(
            &mut s,
            Point::new(8.0, 32.0),
            Point::new(56.0, 32.0),
            Rgba8::new(0, 0, 255, 255),
            1.0,
            1.0,
            5,
        );
        assert!(s.get(32, 32).a > 200);
    }
}
