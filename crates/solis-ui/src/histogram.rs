//! RGB / luminance histogram with levels controls.

use egui::{Color32, Pos2, Sense, Ui};
use solis_image::Surface;

#[derive(Debug, Clone)]
pub struct HistogramData {
    pub r: [u32; 256],
    pub g: [u32; 256],
    pub b: [u32; 256],
    pub lum: [u32; 256],
    pub max: u32,
}

impl Default for HistogramData {
    fn default() -> Self {
        Self {
            r: [0; 256],
            g: [0; 256],
            b: [0; 256],
            lum: [0; 256],
            max: 0,
        }
    }
}

impl HistogramData {
    /// Compute a histogram from a surface. `step` samples every Nth pixel for speed.
    pub fn from_surface(s: &Surface, step: usize) -> Self {
        let mut d = Self::default();
        let step = step.max(1);
        let mut count = 0usize;
        for px in s.data.chunks_exact(4 * step) {
            d.r[px[0] as usize] += 1;
            d.g[px[1] as usize] += 1;
            d.b[px[2] as usize] += 1;
            let lum =
                (0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32) as usize;
            d.lum[lum.min(255)] += 1;
            count += 1;
        }
        let max =
            d.r.iter()
                .chain(d.g.iter())
                .chain(d.b.iter())
                .copied()
                .max()
                .unwrap_or(0)
                .max(1);
        d.max = max;
        let _ = count;
        d
    }
}

pub struct Histogram {
    pub data: HistogramData,
    pub show_r: bool,
    pub show_g: bool,
    pub show_b: bool,
    pub show_lum: bool,
    pub height: f32,
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            data: HistogramData::default(),
            show_r: true,
            show_g: true,
            show_b: true,
            show_lum: false,
            height: 96.0,
        }
    }
}

impl Histogram {
    pub fn set_surface(&mut self, s: &Surface) {
        let step = ((s.len_pixels() / 200_000).max(1)).min(64);
        self.data = HistogramData::from_surface(s, step);
    }

    /// True once a surface has been sampled (max count above zero).
    pub fn has_data(&self) -> bool {
        self.data.max > 0
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let (rect, _resp) = ui.allocate_exact_size(egui::vec2(width, self.height), Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, Color32::from_rgb(16, 17, 20));
        let max = self.data.max.max(1) as f32;
        let draw_channel = |vals: &[u32; 256], color: Color32, painter: &egui::Painter| {
            let mut points = Vec::with_capacity(258);
            points.push(Pos2::new(rect.left(), rect.bottom()));
            for (i, v) in vals.iter().enumerate() {
                let x = rect.left() + rect.width() * i as f32 / 255.0;
                let h = (*v as f32 / max).sqrt() * (rect.height() - 4.0);
                points.push(Pos2::new(x, rect.bottom() - h));
            }
            points.push(Pos2::new(rect.right(), rect.bottom()));
            painter.add(egui::Shape::convex_polygon(
                points,
                color,
                egui::Stroke::NONE,
            ));
        };
        if self.show_lum {
            draw_channel(&self.data.lum, Color32::from_white_alpha(50), &painter);
        }
        if self.show_r {
            draw_channel(
                &self.data.r,
                Color32::from_rgba_unmultiplied(255, 60, 60, 60),
                &painter,
            );
        }
        if self.show_g {
            draw_channel(
                &self.data.g,
                Color32::from_rgba_unmultiplied(60, 255, 60, 60),
                &painter,
            );
        }
        if self.show_b {
            draw_channel(
                &self.data.b,
                Color32::from_rgba_unmultiplied(60, 120, 255, 60),
                &painter,
            );
        }
        // Quarter grid lines
        for i in 1..4 {
            let x = rect.left() + rect.width() * i as f32 / 4.0;
            painter.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                egui::Stroke::new(1.0, Color32::from_white_alpha(18)),
            );
        }
        painter.rect_stroke(
            rect,
            2.0,
            egui::Stroke::new(1.0, Color32::from_white_alpha(40)),
            egui::StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solis_color::Rgba8;

    #[test]
    fn histogram_counts_pixels() {
        let s = Surface::filled(10, 10, Rgba8::new(255, 128, 0, 255));
        let h = HistogramData::from_surface(&s, 1);
        assert_eq!(h.r[255], 100);
        assert_eq!(h.g[128], 100);
        assert_eq!(h.b[0], 100);
        assert_eq!(h.max, 100);
    }
}
