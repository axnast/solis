//! Panels for Solis Canvas: tool shelf, options bar, layers/histogram/navigator, status bar.

use crate::doc::LayerKind;
use crate::ops::FilterKind;
use crate::state;
use crate::tools::{SelectMode, Tool};
use crate::ui::{CanvasApp, Dialog};
use egui::{Color32, RichText, Ui};
use solis_color::{BlendMode, Rgba8};
use solis_image::adjust::Adjustments;

use solis_ui::widgets;

impl CanvasApp {
    // ------------------------------------------------------------ options bar

    pub(crate) fn options_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let icon = self.state.tool.icon();
            let tint = ui.visuals().text_color();
            ui.add(egui::Image::new((icon.texture(ui.ctx()), egui::vec2(16.0, 16.0))).tint(tint));
            ui.label(RichText::new(self.state.tool.name()).strong());
            ui.separator();
            let tool = self.state.tool;
            match tool {
                Tool::RectSelect
                | Tool::EllipseSelect
                | Tool::Lasso
                | Tool::PolySelect
                | Tool::MagicWand => {
                    for m in [
                        SelectMode::Replace,
                        SelectMode::Add,
                        SelectMode::Subtract,
                        SelectMode::Intersect,
                    ] {
                        if ui
                            .selectable_label(self.state.select_mode == m, m.label())
                            .clicked()
                        {
                            self.state.select_mode = m;
                        }
                    }
                    ui.separator();
                    widgets::labeled_slider(
                        ui,
                        "Tolerance",
                        &mut self.prefs.wand_tolerance,
                        0.0..=1.0,
                        2,
                        "",
                    );
                    ui.label("Feather");
                    let mut feather = self.prefs.feather as f32;
                    if ui
                        .add(
                            egui::DragValue::new(&mut feather)
                                .range(0.0..=64.0)
                                .suffix(" px")
                                .speed(0.5),
                        )
                        .changed()
                    {
                        self.prefs.feather = feather.round() as u32;
                    }
                }
                Tool::Brush | Tool::Eraser | Tool::Clone | Tool::Healing => {
                    let b = &mut self.state.brush.brush;
                    widgets::labeled_slider(ui, "Size", &mut b.size, 1.0..=400.0, 0, " px");
                    widgets::labeled_slider(ui, "Hardness", &mut b.hardness, 0.0..=1.0, 2, "");
                    widgets::labeled_slider(ui, "Opacity", &mut b.opacity, 0.0..=1.0, 2, "");
                    widgets::labeled_slider(ui, "Flow", &mut b.flow, 0.0..=1.0, 2, "");
                    ui.separator();
                    widgets::labeled_slider(
                        ui,
                        "Pressure",
                        &mut self.state.pressure,
                        0.05..=1.0,
                        2,
                        "",
                    );
                }
                Tool::Gradient => {
                    for name in crate::tools::GradientSettings::PRESETS {
                        if ui.selectable_label(false, name).clicked() {
                            self.state.gradient = crate::tools::GradientSettings::builtin(name);
                        }
                    }
                    ui.checkbox(&mut self.state.gradient.radial, "Radial");
                    ui.checkbox(&mut self.state.gradient.reverse, "Reverse");
                }
                Tool::Text => {
                    ui.label("Size");
                    ui.add(
                        egui::DragValue::new(&mut self.state.text_style.size)
                            .range(4.0..=400.0)
                            .speed(0.5),
                    );
                    ui.checkbox(&mut self.state.text_style.bold, "Bold");
                    ui.checkbox(&mut self.state.text_style.italic, "Italic");
                    ui.color_edit_button_srgba(&mut color32(self.state.text_style.color));
                }
                Tool::ShapeRect | Tool::ShapeEllipse | Tool::ShapeLine => {
                    ui.checkbox(&mut self.state.shape_fill, "Fill");
                    ui.checkbox(&mut self.state.shape_stroke, "Stroke");
                    widgets::labeled_slider(
                        ui,
                        "Width",
                        &mut self.state.shape_stroke_width,
                        0.5..=64.0,
                        1,
                        " px",
                    );
                }
                Tool::Crop => {
                    ui.label("Drag on the canvas to crop, or use Image > Crop to Selection.");
                }
                Tool::Move => {
                    ui.label("Drag the active layer. Use Layer > Move Layer Up/Down to reorder.");
                }
                _ => {
                    ui.label(RichText::new("Wheel to zoom · Space or middle-drag to pan").weak());
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Fit")
                    .on_hover_text("Fit to window (Ctrl+0)")
                    .clicked()
                {
                    self.state.fit_pending = true;
                }
                if ui
                    .button("100%")
                    .on_hover_text("Actual pixels (Ctrl+1)")
                    .clicked()
                {
                    self.canvas.zoom = 1.0;
                    self.canvas.pan = egui::Vec2::ZERO;
                }
                ui.label(RichText::new(format!("{:.0}%", self.canvas.zoom * 100.0)).monospace());
            });
        });
    }

    // ------------------------------------------------------------ left panel

    pub(crate) fn left_panel(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::section(ui, "Tools");
                egui::Grid::new("tool-grid")
                    .num_columns(2)
                    .spacing([4.0, 4.0])
                    .show(ui, |ui| {
                        for (i, t) in Tool::ALL.iter().enumerate() {
                            let tip = match t.shortcut() {
                                Some(s) => format!("{} ({})", t.name(), s),
                                None => t.name().to_string(),
                            };
                            if widgets::tool_button(ui, t.icon(), &tip, self.state.tool == *t)
                                .clicked()
                            {
                                self.set_tool(*t);
                            }
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });

                widgets::section(ui, "Color");
                let mut c32 = color32(self.state.brush.color);
                if ui.color_edit_button_srgba(&mut c32).changed() {
                    self.state.brush.color = from_color32(c32);
                    self.picker.color = self.state.brush.color;
                }
                let mut b32 = color32(self.state.brush.secondary);
                if ui.color_edit_button_srgba(&mut b32).changed() {
                    self.state.brush.secondary = from_color32(b32);
                }
                ui.horizontal(|ui| {
                    ui.label("Foreground");
                    ui.label("Background");
                    if ui.small_button("Swap").clicked() {
                        std::mem::swap(
                            &mut self.state.brush.color,
                            &mut self.state.brush.secondary,
                        );
                    }
                });
                // Quick swatches.
                let swatches = [
                    Rgba8::BLACK,
                    Rgba8::WHITE,
                    Rgba8::new(128, 128, 128, 255),
                    Rgba8::new(255, 0, 0, 255),
                    Rgba8::new(255, 128, 0, 255),
                    Rgba8::new(255, 255, 0, 255),
                    Rgba8::new(0, 200, 0, 255),
                    Rgba8::new(0, 180, 255, 255),
                    Rgba8::new(40, 80, 255, 255),
                    Rgba8::new(140, 40, 255, 255),
                ];
                ui.horizontal_wrapped(|ui| {
                    for c in swatches {
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                        ui.painter().rect_filled(rect, 2.0, color32(c));
                        ui.painter().rect_stroke(
                            rect,
                            2.0,
                            egui::Stroke::new(1.0, Color32::from_white_alpha(60)),
                            egui::StrokeKind::Inside,
                        );
                        if resp.clicked() {
                            self.state.brush.color = c;
                        }
                    }
                });

                widgets::section(ui, "Brush presets");
                let presets = solis_image::brush::builtin_presets();
                for b in presets {
                    let selected = self.state.brush.brush.name == b.name;
                    if ui
                        .selectable_label(selected, format!("{}  ({} px)", b.name, b.size as i32))
                        .clicked()
                    {
                        let mode = if self.state.tool == Tool::Eraser {
                            solis_image::brush::BrushMode::Erase
                        } else {
                            solis_image::brush::BrushMode::Paint
                        };
                        self.state.brush.brush = solis_image::brush::Brush { mode, ..b };
                    }
                }

                widgets::section(ui, "Brush engine");
                let b = &mut self.state.brush.brush;
                widgets::labeled_slider(ui, "Spacing", &mut b.spacing, 0.02..=2.0, 2, "");
                widgets::labeled_slider(ui, "Roundness", &mut b.roundness, 0.05..=1.0, 2, "");
                widgets::labeled_slider(ui, "Angle", &mut b.angle_deg, 0.0..=180.0, 0, "°");
                widgets::labeled_slider(ui, "Scatter", &mut b.scatter, 0.0..=1.0, 2, "");
                widgets::labeled_slider(ui, "Jitter", &mut b.jitter, 0.0..=1.0, 2, "");

                widgets::section(ui, "Gradient");
                for name in crate::tools::GradientSettings::PRESETS {
                    let selected = false;
                    if ui.selectable_label(selected, name).clicked() {
                        self.state.gradient = crate::tools::GradientSettings::builtin(name);
                    }
                }

                widgets::section(ui, "Document");
                let doc = &self.host.doc;
                widgets::kv_row(ui, "Size", &format!("{} × {} px", doc.width, doc.height));
                widgets::kv_row(ui, "Layers", &format!("{}", doc.layers.len()));
                widgets::kv_row(ui, "Proof", &format!("{} ms", self.state.last_composite_ms));
                widgets::kv_row(ui, "Zoom", &format!("{:.0}%", self.canvas.zoom * 100.0));
            });
    }

    // ----------------------------------------------------------- right panel

    pub(crate) fn right_panel(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::section(ui, "Layers");
                ui.horizontal(|ui| {
                    if ui.button("+").on_hover_text("New layer").clicked() {
                        let _ = self.dispatch("layer.new", ui.ctx());
                    }
                    if widgets::icon_button(
                        ui,
                        solis_ui::icons::Icon::DUPLICATE,
                        "Duplicate layer",
                        false,
                    )
                    .clicked()
                    {
                        let _ = self.dispatch("layer.duplicate", ui.ctx());
                    }
                    if widgets::icon_button(ui, solis_ui::icons::Icon::ARROW_UP, "Move up", false)
                        .clicked()
                    {
                        let _ = self.dispatch("layer.up", ui.ctx());
                    }
                    if widgets::icon_button(
                        ui,
                        solis_ui::icons::Icon::ARROW_DOWN,
                        "Move down",
                        false,
                    )
                    .clicked()
                    {
                        let _ = self.dispatch("layer.down", ui.ctx());
                    }
                    if widgets::icon_button(ui, solis_ui::icons::Icon::CLOSE, "Delete layer", false)
                        .clicked()
                    {
                        let _ = self.dispatch("layer.delete", ui.ctx());
                    }
                    if ui
                        .button("Mask")
                        .on_hover_text("Add mask from selection")
                        .clicked()
                    {
                        let _ = self.dispatch("layer.mask.from_selection", ui.ctx());
                    }
                });

                // Active layer properties.
                let active = self.host.doc.active_layer;
                if let Some(layer) = self.host.doc.layers.get_mut(active) {
                    let mut opacity = layer.opacity;
                    let mut blend = layer.blend;
                    let mut visible = layer.visible;
                    let mut locked = layer.locked;
                    let mut clip = layer.clip_to_below;
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut visible, "Visible");
                        ui.checkbox(&mut locked, "Lock");
                        ui.checkbox(&mut clip, "Clip");
                    });
                    widgets::labeled_slider(ui, "Opacity", &mut opacity, 0.0..=1.0, 2, "");
                    egui::ComboBox::from_id_salt("blend-mode")
                        .selected_text(blend.name())
                        .show_ui(ui, |ui| {
                            for m in BlendMode::ALL {
                                ui.selectable_value(&mut blend, m, m.name());
                            }
                        });
                    layer.opacity = opacity;
                    layer.blend = blend;
                    layer.visible = visible;
                    layer.locked = locked;
                    layer.clip_to_below = clip;
                    if opacity != layer.opacity {
                        self.touch();
                    }
                }

                // Layer stack (top first).
                let mut action: Option<LayerAction> = None;
                let count = self.host.doc.layers.len();
                let names: Vec<(u64, String, &'static str, bool, bool, bool, bool)> = self
                    .host
                    .doc
                    .layers
                    .iter()
                    .map(|l| {
                        (
                            l.id,
                            l.name.clone(),
                            l.kind.label(),
                            l.visible,
                            l.mask.is_some(),
                            l.clip_to_below,
                            l.group.is_some(),
                        )
                    })
                    .collect();
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for idx in (0..count).rev() {
                            let (_, name, kind, visible, has_mask, clip, grouped) = &names[idx];
                            ui.horizontal(|ui| {
                                let eye = if *visible {
                                    solis_ui::icons::Icon::EYE
                                } else {
                                    solis_ui::icons::Icon::EYE_OFF
                                };
                                if widgets::icon_button(ui, eye, "Toggle visibility", *visible)
                                    .clicked()
                                {
                                    action = Some(LayerAction::ToggleVisible(idx));
                                }
                                let label = format!(
                                    "{name}  · {kind}{}{}{}",
                                    if *has_mask { " · mask" } else { "" },
                                    if *clip { " · clip" } else { "" },
                                    if *grouped { " · group" } else { "" }
                                );
                                if ui
                                    .selectable_label(self.host.doc.active_layer == idx, label)
                                    .clicked()
                                {
                                    action = Some(LayerAction::Select(idx));
                                }
                            });
                        }
                    });
                match action {
                    Some(LayerAction::Select(i)) => {
                        self.host.doc.active_layer = i;
                    }
                    Some(LayerAction::ToggleVisible(i)) => {
                        if let Some(l) = self.host.doc.layers.get_mut(i) {
                            l.visible = !l.visible;
                        }
                        self.touch();
                    }
                    None => {}
                }

                // Adjustment controls for the active adjustment layer.
                let adj_kind = self
                    .host
                    .doc
                    .active()
                    .map(|l| matches!(l.kind, LayerKind::Adjustment(_)));
                if adj_kind == Some(true) {
                    widgets::section(ui, "Adjustment layer");
                    if let Some(layer) = self.host.doc.layers.get_mut(self.host.doc.active_layer) {
                        if let LayerKind::Adjustment(adj) = &mut layer.kind {
                            if adjustment_controls(ui, adj) {
                                self.state.touch();
                            }
                        }
                    }
                }

                widgets::section(ui, "Histogram");
                self.histogram.ui(ui);

                widgets::section(ui, "Navigator");
                let mut zoom_pct = self.canvas.zoom * 100.0;
                if ui
                    .add(
                        egui::Slider::new(&mut zoom_pct, 2.0..=3200.0)
                            .logarithmic(true)
                            .suffix("%"),
                    )
                    .changed()
                {
                    self.canvas.zoom = (zoom_pct / 100.0).clamp(0.02, 64.0);
                }
                ui.horizontal(|ui| {
                    if ui.button("Fit").clicked() {
                        self.state.fit_pending = true;
                    }
                    if ui.button("100%").clicked() {
                        self.canvas.zoom = 1.0;
                        self.canvas.pan = egui::Vec2::ZERO;
                    }
                    if ui.button("Export…").clicked() {
                        self.export_path = crate::ui::default_export_name(&self.host);
                        self.dialog = Dialog::Export;
                    }
                });
            });
    }

    // ------------------------------------------------------------ status bar

    pub(crate) fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.shell.status);
            ui.separator();
            ui.label(format!(
                "{} × {}",
                self.host.doc.width, self.host.doc.height
            ));
            if let Some((x, y)) = self.cursor_px {
                ui.separator();
                ui.label(format!("x {x}, y {y}"));
            }
            ui.separator();
            ui.label(format!("{:.0}%", self.canvas.zoom * 100.0));
            ui.separator();
            ui.label(format!(
                "composite {}",
                state::format_ms(self.state.last_composite_ms)
            ));
            if let Some((msg, ok)) = self.state.notice_visible() {
                ui.separator();
                ui.label(RichText::new(msg).color(if *ok {
                    Color32::from_rgb(120, 220, 150)
                } else {
                    Color32::from_rgb(240, 170, 90)
                }));
            }
            if let Some((label, job)) = &self.state.job {
                ui.separator();
                ui.label(format!("{label}…"));
                ui.add(egui::ProgressBar::new(job.fraction()).desired_width(120.0));
                if ui.small_button("Cancel").clicked() {
                    job.cancel();
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = self.host.document_name(state::DOC_EXT);
                let dirty = if self.host.dirty { " •" } else { "" };
                ui.label(RichText::new(format!("{name}{dirty}")).monospace());
                ui.separator();
                ui.label(RichText::new(format!("Solis Canvas v{}", state::APP_VERSION)).weak());
            });
        });
    }
}

enum LayerAction {
    Select(usize),
    ToggleVisible(usize),
}

fn color32(c: Rgba8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}
fn from_color32(c: Color32) -> Rgba8 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba8::new(r, g, b, a)
}

/// Adjustment sliders shared by the adjustment-layer panel and the dialog.
/// Returns true if any value changed.
pub fn adjustment_controls(ui: &mut Ui, adj: &mut Adjustments) -> bool {
    let mut changed = false;
    egui::Grid::new("adj-controls")
        .num_columns(2)
        .show(ui, |ui| {
            changed |=
                widgets::labeled_slider(ui, "Exposure", &mut adj.exposure, -4.0..=4.0, 2, " EV");
            ui.end_row();
            changed |=
                widgets::labeled_slider(ui, "Contrast", &mut adj.contrast, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |=
                widgets::labeled_slider(ui, "Brightness", &mut adj.brightness, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |=
                widgets::labeled_slider(ui, "Highlights", &mut adj.highlights, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |= widgets::labeled_slider(ui, "Shadows", &mut adj.shadows, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |=
                widgets::labeled_slider(ui, "Saturation", &mut adj.saturation, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |=
                widgets::labeled_slider(ui, "Vibrance", &mut adj.vibrance, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |=
                widgets::labeled_slider(ui, "Temperature", &mut adj.temperature, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |= widgets::labeled_slider(ui, "Tint", &mut adj.tint, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |= widgets::labeled_slider(ui, "Hue", &mut adj.hue, -180.0..=180.0, 0, "°");
            ui.end_row();
            changed |= widgets::labeled_slider(ui, "Clarity", &mut adj.clarity, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |= widgets::labeled_slider(ui, "Dehaze", &mut adj.dehaze, -1.0..=1.0, 2, "");
            ui.end_row();
            changed |= widgets::labeled_slider(ui, "Sharpen", &mut adj.sharpen, 0.0..=4.0, 2, "");
            ui.end_row();
            changed |=
                widgets::labeled_slider(ui, "Blur", &mut adj.blur_radius, 0.0..=40.0, 1, " px");
            ui.end_row();
            changed |= widgets::labeled_slider(ui, "Vignette", &mut adj.vignette, 0.0..=1.0, 2, "");
            ui.end_row();
            changed |= widgets::labeled_slider(ui, "Grain", &mut adj.grain, 0.0..=1.0, 2, "");
            ui.end_row();
        });
    ui.horizontal(|ui| {
        if ui.button("Reset").clicked() {
            *adj = Adjustments::default();
            changed = true;
        }
        if let Some(k) = filter_kind_hint(adj) {
            ui.label(RichText::new(format!("Similar to: {}", k.name())).weak());
        }
    });
    changed
}

fn filter_kind_hint(adj: &Adjustments) -> Option<FilterKind> {
    if adj.saturation <= -0.99 && adj.is_identity() {
        return Some(FilterKind::Grayscale);
    }
    None
}
