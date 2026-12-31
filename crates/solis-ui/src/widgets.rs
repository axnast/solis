//! Small reusable widgets: labeled slider, section header, tool button, tag chip.

use egui::{Color32, Response, RichText, Ui};

/// A compact labeled slider with a numeric readout. Returns true if changed.
pub fn labeled_slider(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    decimals: usize,
    suffix: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0));
        let resp = ui.add(
            egui::Slider::new(value, range)
                .show_value(true)
                .max_decimals(decimals)
                .suffix(suffix),
        );
        changed = resp.changed();
    });
    changed
}

/// A section header with a subtle underline.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).strong().size(13.0));
    ui.separator();
}

/// A selectable tool button with an icon and tooltip.
///
/// The icon is tinted from the widget's text colour so it tracks the theme and
/// the selected state without needing a second asset.
pub fn tool_button(
    ui: &mut Ui,
    icon: crate::icons::Icon,
    tooltip: &str,
    selected: bool,
) -> Response {
    let tint = if selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().text_color()
    };
    let tex = icon.texture(ui.ctx());
    let image = egui::Image::new((tex, egui::vec2(16.0, 16.0))).tint(tint);
    let button = egui::Button::image(image)
        .selected(selected)
        .min_size(egui::vec2(32.0, 28.0));
    ui.add(button).on_hover_text(tooltip)
}

/// A small square icon button for inline panel controls (layer visibility,
/// lock, delete, reorder).
///
/// These used to be Unicode symbols (`▲`, `✕`, `👁`), none of which the bundled
/// fonts contain, so they drew as empty boxes. An icon button needs no label.
pub fn icon_button(
    ui: &mut Ui,
    icon: crate::icons::Icon,
    tooltip: &str,
    selected: bool,
) -> Response {
    let tint = if selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    let tex = icon.texture(ui.ctx());
    let image = egui::Image::new((tex, egui::vec2(12.0, 12.0))).tint(tint);
    let button = egui::Button::image(image)
        .selected(selected)
        .min_size(egui::vec2(20.0, 18.0));
    ui.add(button).on_hover_text(tooltip)
}

/// A small colored tag chip.
pub fn chip(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(11.0),
        Color32::WHITE,
    );
    let size = galley.size() + egui::vec2(12.0, 4.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    ui.painter().rect_filled(rect, 8.0, color);
    ui.painter()
        .galley(rect.min + egui::vec2(6.0, 2.0), galley, Color32::WHITE);
}

/// A "not implemented in this build" notice for features that are documented but absent.
/// This keeps the UI honest instead of offering dead controls.
pub fn unavailable_notice(ui: &mut Ui, feature: &str) {
    ui.label(
        RichText::new(format!("{feature} is not available in this build."))
            .color(Color32::from_rgb(230, 180, 80))
            .italics(),
    );
}

/// A two-column key/value row for inspectors.
pub fn kv_row(ui: &mut Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(12.0).weak());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).size(12.0).monospace());
        });
    });
}

/// Draw a tiny checkerboard swatch (used for alpha previews).
pub fn alpha_swatch(ui: &mut Ui, size: egui::Vec2, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let cell = 6.0;
    let cols = (rect.width() / cell).ceil() as i32;
    let rows = (rect.height() / cell).ceil() as i32;
    for r in 0..rows {
        for c in 0..cols {
            let col = if (r + c) % 2 == 0 {
                Color32::from_rgb(90, 90, 94)
            } else {
                Color32::from_rgb(70, 70, 74)
            };
            let min = rect.min + egui::vec2(c as f32 * cell, r as f32 * cell);
            painter.rect_filled(
                egui::Rect::from_min_size(min, egui::vec2(cell, cell)).intersect(rect),
                0.0,
                col,
            );
        }
    }
    painter.rect_filled(rect, 2.0, color);
    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, Color32::from_white_alpha(50)),
        egui::StrokeKind::Inside,
    );
    resp
}
