//! Compact timeline ruler and clip strip used by video/audio/animation apps.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui};

#[derive(Debug, Clone)]
pub struct TimelineClip {
    pub name: String,
    pub start: f64,
    pub duration: f64,
    pub color: Color32,
}

#[derive(Debug, Clone, Default)]
pub struct TimelineStrip {
    pub duration: f64,
    pub pixels_per_second: f32,
    pub scroll: f32,
    pub playhead: f64,
    pub tracks: Vec<Vec<TimelineClip>>,
    pub selected: Option<(usize, usize)>,
}

impl TimelineStrip {
    pub fn time_to_x(&self, t: f64, rect: Rect) -> f32 {
        rect.left() + (t as f32 * self.pixels_per_second) - self.scroll
    }

    pub fn x_to_time(&self, x: f32, rect: Rect) -> f64 {
        ((x - rect.left() + self.scroll) / self.pixels_per_second.max(1e-3)) as f64
    }

    pub fn zoom(&mut self, delta: f32) {
        self.pixels_per_second = (self.pixels_per_second * delta).clamp(2.0, 400.0);
    }

    pub fn fit(&mut self, width: f32) {
        if self.duration > 0.0 && width > 0.0 {
            self.pixels_per_second = (width / self.duration as f32).clamp(2.0, 400.0);
            self.scroll = 0.0;
        }
    }

    /// Draw the strip. Returns true if the playhead was scrubbed by the user.
    pub fn ui(&mut self, ui: &mut Ui, height: f32) -> bool {
        let width = ui.available_width();
        let (rect, resp) =
            ui.allocate_exact_size(egui::vec2(width, height), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 2.0, Color32::from_rgb(16, 17, 20));

        let ruler_h = 18.0;
        let track_h = ((height - ruler_h) / self.tracks.len().max(1) as f32).clamp(14.0, 64.0);
        let mut scrubbed = false;

        // Ruler ticks: pick a nice step so labels don't overlap
        let target_px = 80.0;
        let raw_step = target_px / self.pixels_per_second.max(1e-3);
        let steps = [
            0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0,
            600.0,
        ];
        let step = steps
            .iter()
            .copied()
            .find(|s| *s as f32 >= raw_step)
            .unwrap_or(600.0);
        let t0 = self.x_to_time(rect.left(), rect).max(0.0);
        let t1 = self.x_to_time(rect.right(), rect);
        let mut t = (t0 / step).floor() * step;
        while t <= t1 {
            let x = self.time_to_x(t, rect);
            if x >= rect.left() - 1.0 && x <= rect.right() + 1.0 {
                painter.line_segment(
                    [Pos2::new(x, rect.top()), Pos2::new(x, rect.top() + ruler_h)],
                    Stroke::new(1.0, Color32::from_white_alpha(90)),
                );
                let label = if step >= 1.0 {
                    format!("{:.0}s", t)
                } else {
                    format!("{:.2}s", t)
                };
                painter.text(
                    Pos2::new(x + 3.0, rect.top() + 2.0),
                    egui::Align2::LEFT_TOP,
                    label,
                    egui::FontId::monospace(10.0),
                    Color32::from_white_alpha(140),
                );
            }
            t += step;
        }

        // Tracks
        for (ti, track) in self.tracks.iter().enumerate() {
            let y = rect.top() + ruler_h + ti as f32 * track_h;
            if y > rect.bottom() {
                break;
            }
            let lane = Rect::from_min_max(
                Pos2::new(rect.left(), y),
                Pos2::new(rect.right(), (y + track_h).min(rect.bottom())),
            );
            painter.rect_filled(
                lane,
                0.0,
                if ti % 2 == 0 {
                    Color32::from_rgb(22, 24, 28)
                } else {
                    Color32::from_rgb(26, 28, 33)
                },
            );
            for (ci, clip) in track.iter().enumerate() {
                let x0 = self.time_to_x(clip.start, rect);
                let x1 = self.time_to_x(clip.start + clip.duration, rect);
                let cr = Rect::from_min_max(
                    Pos2::new(x0.max(lane.left()), lane.top() + 2.0),
                    Pos2::new(x1.min(lane.right()), lane.bottom() - 2.0),
                );
                if cr.width() <= 0.5 {
                    continue;
                }
                let selected = self.selected == Some((ti, ci));
                painter.rect_filled(cr, 3.0, clip.color);
                painter.rect_stroke(
                    cr,
                    3.0,
                    Stroke::new(
                        if selected { 2.0 } else { 1.0 },
                        if selected {
                            Color32::WHITE
                        } else {
                            Color32::from_black_alpha(120)
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                if cr.width() > 30.0 {
                    painter.text(
                        cr.min + egui::vec2(4.0, 2.0),
                        egui::Align2::LEFT_TOP,
                        &clip.name,
                        egui::FontId::proportional(11.0),
                        Color32::WHITE,
                    );
                }
            }
        }

        // Playhead
        let px = self.time_to_x(self.playhead, rect);
        if px >= rect.left() && px <= rect.right() {
            painter.line_segment(
                [Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())],
                Stroke::new(1.5, Color32::from_rgb(255, 80, 80)),
            );
        }

        // Interaction: click/drag in ruler scrubs, click in lanes selects clips
        if let Some(ptr) = resp.interact_pointer_pos() {
            if (ptr.y <= rect.top() + ruler_h || resp.dragged())
                && (ptr.y <= rect.top() + ruler_h || resp.drag_started())
            {
                let t = self
                    .x_to_time(ptr.x, rect)
                    .clamp(0.0, self.duration.max(0.0));
                if (t - self.playhead).abs() > 1e-9 {
                    self.playhead = t;
                    scrubbed = true;
                }
            }
        }
        if resp.clicked() {
            if let Some(ptr) = resp.interact_pointer_pos() {
                if ptr.y > rect.top() + ruler_h {
                    let ti = ((ptr.y - rect.top() - ruler_h) / track_h) as usize;
                    if let Some(track) = self.tracks.get(ti) {
                        let t = self.x_to_time(ptr.x, rect);
                        self.selected = track
                            .iter()
                            .enumerate()
                            .find(|(_, c)| t >= c.start && t <= c.start + c.duration)
                            .map(|(ci, _)| (ti, ci));
                    }
                }
            }
        }
        if resp.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta);
            if scroll.y.abs() > 0.0 && ui.input(|i| i.modifiers.ctrl) {
                self.zoom((scroll.y * 0.002).exp());
            } else if scroll.x.abs() > 0.0 || scroll.y.abs() > 0.0 {
                self.scroll = (self.scroll - scroll.x - scroll.y).max(0.0);
            }
        }
        painter.rect_stroke(
            rect,
            2.0,
            Stroke::new(1.0, Color32::from_white_alpha(40)),
            egui::StrokeKind::Inside,
        );
        scrubbed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_x_roundtrip() {
        let s = TimelineStrip {
            duration: 10.0,
            pixels_per_second: 50.0,
            scroll: 20.0,
            ..Default::default()
        };
        let rect = Rect::from_min_size(Pos2::new(100.0, 0.0), egui::vec2(600.0, 100.0));
        let x = s.time_to_x(3.0, rect);
        assert!((s.x_to_time(x, rect) - 3.0).abs() < 1e-4);
    }
    #[test]
    fn fit_uses_full_width() {
        let mut s = TimelineStrip {
            duration: 20.0,
            ..Default::default()
        };
        s.fit(400.0);
        assert!((s.pixels_per_second - 20.0).abs() < 1e-3);
    }
}
