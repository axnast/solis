//! Color picker with RGB/HSV/hex entry, alpha, and recent swatches.

use egui::{Color32, Ui};

#[derive(Debug, Clone)]
pub struct ColorPicker {
    pub color: solis_color::Rgba8,
    pub recent: Vec<solis_color::Rgba8>,
    pub hex_input: String,
}

impl Default for ColorPicker {
    fn default() -> Self {
        Self {
            color: solis_color::Rgba8::BLACK,
            recent: Vec::new(),
            hex_input: "#000000".into(),
        }
    }
}

impl ColorPicker {
    /// Show the picker. Returns true if the color changed.
    pub fn ui(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        let mut c32 =
            Color32::from_rgba_unmultiplied(self.color.r, self.color.g, self.color.b, self.color.a);
        ui.horizontal(|ui| {
            ui.label("Color");
            if ui.color_edit_button_srgba(&mut c32).changed() {
                let [r, g, b, a] = c32.to_srgba_unmultiplied();
                self.color = solis_color::Rgba8::new(r, g, b, a);
                self.hex_input = format!("#{:02x}{:02x}{:02x}", r, g, b);
                changed = true;
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.hex_input)
                    .desired_width(72.0)
                    .font(egui::TextStyle::Monospace),
            );
            if ui.button("Apply").clicked() {
                if let Some(c) = parse_hex(&self.hex_input) {
                    self.color = solis_color::Rgba8::new(c.r, c.g, c.b, self.color.a);
                    changed = true;
                }
            }
        });
        if changed && !self.recent.contains(&self.color) {
            self.recent.insert(0, self.color);
            self.recent.truncate(12);
        }
        if !self.recent.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (i, c) in self.recent.iter().enumerate() {
                    let col = Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a);
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                    ui.painter().rect_filled(rect, 3.0, col);
                    ui.painter().rect_stroke(
                        rect,
                        3.0,
                        egui::Stroke::new(1.0, Color32::from_white_alpha(80)),
                        egui::StrokeKind::Inside,
                    );
                    if resp.clicked() {
                        self.color = *c;
                        changed = true;
                    }
                    let _ = i;
                }
            });
        }
        changed
    }
}

/// Parse `#rrggbb` or `#rgb` into a color.
pub fn parse_hex(s: &str) -> Option<solis_color::Rgba8> {
    let s = s.trim().trim_start_matches('#');
    let (r, g, b) = match s.len() {
        6 => (
            u8::from_str_radix(&s[0..2], 16).ok()?,
            u8::from_str_radix(&s[2..4], 16).ok()?,
            u8::from_str_radix(&s[4..6], 16).ok()?,
        ),
        3 => {
            let d = |i: usize| u8::from_str_radix(&s[i..i + 1], 16).ok().map(|v| v * 17);
            (d(0)?, d(1)?, d(2)?)
        }
        _ => return None,
    };
    Some(solis_color::Rgba8::new(r, g, b, 255))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_hex_forms() {
        assert_eq!(
            parse_hex("#ff8000").unwrap(),
            solis_color::Rgba8::new(255, 128, 0, 255)
        );
        assert_eq!(
            parse_hex("fff").unwrap(),
            solis_color::Rgba8::new(255, 255, 255, 255)
        );
        assert!(parse_hex("zzz").is_none());
        assert!(parse_hex("#12345").is_none());
    }
}
