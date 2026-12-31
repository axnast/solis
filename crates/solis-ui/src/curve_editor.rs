//! Interactive tone-curve editor (RGB master + per-channel) with monotone cubic interpolation.

use egui::{Color32, Pos2, Sense, Stroke, Ui};

#[derive(Debug, Clone)]
pub struct CurveEditor {
    /// Control points in 0..1 space, sorted by x. Endpoints are always present.
    pub points: Vec<Pos2>,
    pub channel: usize, // 0=RGB, 1=R, 2=G, 3=B
    pub selected: Option<usize>,
}

impl Default for CurveEditor {
    fn default() -> Self {
        Self {
            points: vec![Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)],
            channel: 0,
            selected: None,
        }
    }
}

impl CurveEditor {
    pub fn reset(&mut self) {
        self.points = vec![Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)];
        self.selected = None;
    }

    /// Evaluate the curve at `x` (0..1) using monotone cubic Hermite interpolation.
    pub fn eval(&self, x: f32) -> f32 {
        eval_monotone(&self.points, x).clamp(0.0, 1.0)
    }

    /// Build a 256-entry LUT for fast application.
    pub fn lut(&self) -> [u8; 256] {
        let mut lut = [0u8; 256];
        for i in 0..256 {
            let x = i as f32 / 255.0;
            lut[i] = (self.eval(x) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
        lut
    }

    /// Draw the editor. Returns true if the curve changed.
    pub fn ui(&mut self, ui: &mut Ui, height: f32) -> bool {
        let width = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(width, height), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, Color32::from_rgb(16, 17, 20));

        // Grid
        for i in 0..=4 {
            let t = i as f32 / 4.0;
            let x = rect.left() + rect.width() * t;
            let y = rect.bottom() - rect.height() * t;
            painter.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                Stroke::new(1.0, Color32::from_white_alpha(18)),
            );
            painter.line_segment(
                [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                Stroke::new(1.0, Color32::from_white_alpha(18)),
            );
        }
        // Identity reference
        painter.line_segment(
            [rect.left_bottom(), rect.right_top()],
            Stroke::new(1.0, Color32::from_white_alpha(30)),
        );

        let to_screen = |p: Pos2| {
            Pos2::new(
                rect.left() + p.x * rect.width(),
                rect.bottom() - p.y * rect.height(),
            )
        };
        let to_unit = |p: Pos2| {
            Pos2::new(
                ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
                ((rect.bottom() - p.y) / rect.height()).clamp(0.0, 1.0),
            )
        };

        let mut changed = false;
        // Interaction
        if let Some(ptr) = resp.interact_pointer_pos() {
            let up = to_unit(ptr);
            if resp.double_clicked() {
                // Double click on a point removes it (endpoints stay).
                if let Some(i) = self.nearest_point(up, 0.05) {
                    if i != 0 && i != self.points.len() - 1 {
                        self.points.remove(i);
                        changed = true;
                    }
                } else if self.points.len() < 16 {
                    let idx = self.insert_point(up);
                    self.selected = Some(idx);
                    changed = true;
                }
            } else if resp.dragged() || resp.clicked() {
                if self.selected.is_none() {
                    if let Some(i) = self.nearest_point(up, 0.07) {
                        self.selected = Some(i);
                    } else if self.points.len() < 16 && resp.dragged() {
                        let idx = self.insert_point(up);
                        self.selected = Some(idx);
                        changed = true;
                    }
                }
                if let Some(i) = self.selected {
                    if i < self.points.len() {
                        let lo = if i == 0 {
                            0.0
                        } else {
                            self.points[i - 1].x + 0.01
                        };
                        let hi = if i == self.points.len() - 1 {
                            1.0
                        } else {
                            self.points[i + 1].x - 0.01
                        };
                        let x = if i == 0 {
                            0.0
                        } else if i == self.points.len() - 1 {
                            1.0
                        } else {
                            up.x.clamp(lo, hi.max(lo))
                        };
                        let p = Pos2::new(x, up.y);
                        if (p - self.points[i]).length() > 1e-5 {
                            self.points[i] = p;
                            changed = true;
                        }
                    }
                }
            }
        }
        if resp.drag_stopped() || resp.clicked() {
            self.selected = None;
        }

        // Curve polyline
        let color = match self.channel {
            1 => Color32::from_rgb(255, 90, 90),
            2 => Color32::from_rgb(90, 255, 120),
            3 => Color32::from_rgb(90, 150, 255),
            _ => Color32::from_rgb(230, 232, 238),
        };
        let mut poly = Vec::with_capacity(65);
        for i in 0..=64 {
            let x = i as f32 / 64.0;
            poly.push(to_screen(Pos2::new(x, self.eval(x))));
        }
        painter.add(egui::Shape::line(poly, Stroke::new(1.6, color)));
        for (i, p) in self.points.iter().enumerate() {
            let sp = to_screen(*p);
            let selected = self.selected == Some(i);
            painter.circle_filled(sp, if selected { 5.0 } else { 3.5 }, color);
            if selected {
                painter.circle_stroke(sp, 6.0, Stroke::new(1.0, Color32::WHITE));
            }
        }
        painter.rect_stroke(
            rect,
            2.0,
            Stroke::new(1.0, Color32::from_white_alpha(40)),
            egui::StrokeKind::Inside,
        );
        changed
    }

    fn nearest_point(&self, p: Pos2, max_dist: f32) -> Option<usize> {
        let mut best = None;
        let mut best_d = max_dist;
        for (i, q) in self.points.iter().enumerate() {
            let d = (*q - p).length();
            if d < best_d {
                best_d = d;
                best = Some(i);
            }
        }
        best
    }

    fn insert_point(&mut self, p: Pos2) -> usize {
        let idx = self
            .points
            .iter()
            .position(|q| q.x > p.x)
            .unwrap_or(self.points.len());
        self.points.insert(idx, p);
        idx
    }
}

/// Monotone cubic (Fritsch–Carlson) interpolation; avoids overshoot between points.
pub fn eval_monotone(points: &[Pos2], x: f32) -> f32 {
    let n = points.len();
    if n == 0 {
        return x;
    }
    if n == 1 {
        return points[0].y;
    }
    if x <= points[0].x {
        return points[0].y;
    }
    if x >= points[n - 1].x {
        return points[n - 1].y;
    }
    let mut k = 0;
    while k + 2 < n && points[k + 1].x < x {
        k += 1;
    }
    let p0 = points[k];
    let p1 = points[k + 1];
    let dx = (p1.x - p0.x).max(1e-6);
    let slope = (p1.y - p0.y) / dx;

    let tangent = |i: usize| -> f32 {
        if i == 0 {
            (points[1].y - points[0].y) / (points[1].x - points[0].x).max(1e-6)
        } else if i == n - 1 {
            (points[n - 1].y - points[n - 2].y) / (points[n - 1].x - points[n - 2].x).max(1e-6)
        } else {
            let s0 = (points[i].y - points[i - 1].y) / (points[i].x - points[i - 1].x).max(1e-6);
            let s1 = (points[i + 1].y - points[i].y) / (points[i + 1].x - points[i].x).max(1e-6);
            if s0 * s1 <= 0.0 {
                0.0
            } else {
                (s0 + s1) * 0.5
            }
        }
    };
    let mut m0 = tangent(k);
    let mut m1 = tangent(k + 1);
    // Clamp tangents to preserve monotonicity.
    if slope.abs() < 1e-6 {
        m0 = 0.0;
        m1 = 0.0;
    } else {
        let a = m0 / slope;
        let b = m1 / slope;
        let s = a * a + b * b;
        if s > 9.0 {
            let t = 3.0 / s.sqrt();
            m0 = t * a * slope;
            m1 = t * b * slope;
        }
    }
    let t = (x - p0.x) / dx;
    let t2 = t * t;
    let t3 = t2 * t;
    let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
    let h10 = t3 - 2.0 * t2 + t;
    let h01 = -2.0 * t3 + 3.0 * t2;
    let h11 = t3 - t2;
    h00 * p0.y + h10 * dx * m0 + h01 * p1.y + h11 * dx * m1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_curve_is_identity() {
        let c = CurveEditor::default();
        for i in 0..=10 {
            let x = i as f32 / 10.0;
            assert!((c.eval(x) - x).abs() < 1e-3, "x={x} eval={}", c.eval(x));
        }
    }

    #[test]
    fn curve_through_control_points() {
        let pts = vec![
            Pos2::new(0.0, 0.0),
            Pos2::new(0.5, 0.8),
            Pos2::new(1.0, 1.0),
        ];
        assert!((eval_monotone(&pts, 0.5) - 0.8).abs() < 1e-4);
        assert!((eval_monotone(&pts, 0.0) - 0.0).abs() < 1e-4);
        assert!((eval_monotone(&pts, 1.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn lut_is_monotonic_for_monotonic_points() {
        let c = CurveEditor {
            points: vec![
                Pos2::new(0.0, 0.0),
                Pos2::new(0.4, 0.6),
                Pos2::new(1.0, 1.0),
            ],
            channel: 0,
            selected: None,
        };
        let lut = c.lut();
        for w in lut.windows(2) {
            assert!(w[0] <= w[1], "lut not monotonic: {} > {}", w[0], w[1]);
        }
    }
}
