//! Solis design language: palette, spacing, typography and egui `Visuals` mapping.

use egui::{Color32, CornerRadius, Stroke, Visuals};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Theme {
    #[default]
    Dark,
    Light,
    /// High-contrast dark for low-quality displays.
    Contrast,
}

/// Solis color tokens (dark theme values; light theme derived by `palette`).
pub struct Palette {
    pub bg: Color32,
    pub panel: Color32,
    pub panel_alt: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text_weak: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub canvas_bg: Color32,
    pub selection: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(18, 20, 24),
            panel: Color32::from_rgb(28, 31, 37),
            panel_alt: Color32::from_rgb(36, 40, 48),
            border: Color32::from_rgb(52, 57, 68),
            text: Color32::from_rgb(232, 235, 240),
            text_weak: Color32::from_rgb(150, 157, 170),
            accent: Color32::from_rgb(76, 160, 255),
            accent_hover: Color32::from_rgb(110, 180, 255),
            danger: Color32::from_rgb(235, 92, 92),
            success: Color32::from_rgb(96, 200, 140),
            warning: Color32::from_rgb(240, 190, 80),
            canvas_bg: Color32::from_rgb(12, 13, 16),
            selection: Color32::from_rgb(60, 120, 220),
        }
    }

    pub fn light() -> Self {
        Self {
            bg: Color32::from_rgb(240, 241, 244),
            panel: Color32::from_rgb(250, 250, 252),
            panel_alt: Color32::from_rgb(232, 234, 239),
            border: Color32::from_rgb(200, 204, 212),
            text: Color32::from_rgb(24, 26, 30),
            text_weak: Color32::from_rgb(100, 106, 118),
            accent: Color32::from_rgb(30, 110, 230),
            accent_hover: Color32::from_rgb(50, 130, 250),
            danger: Color32::from_rgb(200, 50, 50),
            success: Color32::from_rgb(30, 150, 90),
            warning: Color32::from_rgb(190, 130, 20),
            canvas_bg: Color32::from_rgb(210, 212, 218),
            selection: Color32::from_rgb(120, 170, 250),
        }
    }

    pub fn contrast() -> Self {
        let mut p = Self::dark();
        p.bg = Color32::BLACK;
        p.panel = Color32::from_rgb(10, 10, 10);
        p.panel_alt = Color32::from_rgb(24, 24, 24);
        p.border = Color32::from_rgb(140, 140, 140);
        p.text = Color32::WHITE;
        p.text_weak = Color32::from_rgb(200, 200, 200);
        p
    }
}

impl Theme {
    pub fn palette(self) -> Palette {
        match self {
            Theme::Dark => Palette::dark(),
            Theme::Light => Palette::light(),
            Theme::Contrast => Palette::contrast(),
        }
    }

    /// Build egui visuals from this theme.
    pub fn visuals(self) -> Visuals {
        let p = self.palette();
        let mut v = if matches!(self, Theme::Light) {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        v.override_text_color = Some(p.text);
        v.panel_fill = p.panel;
        v.window_fill = p.panel;
        v.extreme_bg_color = p.bg;
        v.faint_bg_color = p.panel_alt;
        v.window_stroke = Stroke::new(1.0, p.border);
        v.window_corner_radius = CornerRadius::same(6);
        v.menu_corner_radius = CornerRadius::same(6);
        v.selection.bg_fill = p.selection;
        v.selection.stroke = Stroke::new(1.0, p.text);
        v.hyperlink_color = p.accent;

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = p.panel;
        w.noninteractive.weak_bg_fill = p.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        w.inactive.bg_fill = p.panel_alt;
        w.inactive.weak_bg_fill = p.panel_alt;
        w.inactive.bg_stroke = Stroke::new(1.0, p.border);
        w.inactive.fg_stroke = Stroke::new(1.0, p.text);
        w.hovered.bg_fill = p.border;
        w.hovered.weak_bg_fill = p.border;
        w.hovered.bg_stroke = Stroke::new(1.0, p.accent_hover);
        w.hovered.fg_stroke = Stroke::new(1.0, p.text);
        w.active.bg_fill = p.accent;
        w.active.weak_bg_fill = p.accent;
        w.active.bg_stroke = Stroke::new(1.0, p.accent_hover);
        w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
        w.open.bg_fill = p.panel_alt;
        w.open.weak_bg_fill = p.panel_alt;
        w.open.bg_stroke = Stroke::new(1.0, p.accent);
        w.open.fg_stroke = Stroke::new(1.0, p.text);
        v
    }

    /// Apply theme and spacing to an egui context.
    pub fn apply(self, ctx: &egui::Context) {
        ctx.set_visuals(self.visuals());
        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(6.0, 5.0);
            style.spacing.button_padding = egui::vec2(8.0, 4.0);
            style.spacing.window_margin = egui::Margin::same(8);
            style.spacing.scroll.bar_width = 10.0;
        });
    }
}

/// Standard spacing constants.
pub mod space {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const PANEL: f32 = 260.0;
}

/// Convert a Solis color into an egui color.
pub fn to_color32(c: solis_color::Rgba8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// Convert an egui color into a Solis color.
pub fn from_color32(c: Color32) -> solis_color::Rgba8 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    solis_color::Rgba8::new(r, g, b, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn themes_have_distinct_backgrounds() {
        assert_ne!(Theme::Dark.palette().bg, Theme::Light.palette().bg);
        assert_ne!(Theme::Dark.palette().bg, Theme::Contrast.palette().bg);
    }
    #[test]
    fn color_roundtrip_opaque_is_exact() {
        let c = solis_color::Rgba8::new(10, 20, 30, 255);
        assert_eq!(from_color32(to_color32(c)), c);
    }

    #[test]
    fn translucent_roundtrip_within_premultiplication_error() {
        // egui stores premultiplied colors, so low-alpha values lose a little precision.
        let c = solis_color::Rgba8::new(120, 140, 200, 128);
        let back = from_color32(to_color32(c));
        assert_eq!(back.a, c.a);
        assert!((back.r as i32 - c.r as i32).abs() <= 3);
        assert!((back.g as i32 - c.g as i32).abs() <= 3);
        assert!((back.b as i32 - c.b as i32).abs() <= 3);
    }
}
