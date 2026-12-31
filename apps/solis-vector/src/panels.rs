//! Panels: options bar, tool shelf, layers/swatches/brushes/gradient panels,
//! properties inspector and status bar.

use crate::doc::{
    self, BrushKind, BrushStyle, Document, FillStroke, LiveShape, PaintStyle, StrokePaint,
};
use crate::state::{self, Tool};
use crate::ui::VectorApp;
use egui::{Color32, RichText, Ui};
use solis_color::Rgba8;
use solis_geom::Point;
use solis_ui::widgets;

impl VectorApp {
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
                Tool::Rect => {
                    widgets::labeled_slider(
                        ui,
                        "Corner",
                        &mut self.prefs.rect_corner,
                        0.0..=200.0,
                        1,
                        " u",
                    );
                }
                Tool::Polygon => {
                    ui.label("Sides");
                    let mut s = self.prefs.polygon_sides;
                    if ui
                        .add(egui::DragValue::new(&mut s).range(3..=64).speed(0.2))
                        .changed()
                    {
                        self.prefs.polygon_sides = s.max(3);
                    }
                }
                Tool::Star => {
                    ui.label("Points");
                    let mut p = self.prefs.star_points;
                    if ui
                        .add(egui::DragValue::new(&mut p).range(3..=64).speed(0.2))
                        .changed()
                    {
                        self.prefs.star_points = p.max(3);
                    }
                    widgets::labeled_slider(
                        ui,
                        "Inner",
                        &mut self.prefs.star_inner,
                        0.05..=0.95,
                        2,
                        "",
                    );
                }
                Tool::Spiral => {
                    widgets::labeled_slider(
                        ui,
                        "Turns",
                        &mut self.prefs.spiral_turns,
                        0.5..=20.0,
                        1,
                        "",
                    );
                }
                Tool::Arc => {
                    ui.label(RichText::new("Drag to sweep a half ellipse").weak());
                }
                Tool::Pen | Tool::Curvature | Tool::Pencil => {
                    ui.label(
                        RichText::new("Click to place anchors · Enter to finish · Esc to cancel")
                            .weak(),
                    );
                }
                Tool::Brush => {
                    let brush_name = self
                        .state
                        .brush
                        .as_ref()
                        .map(|b| b.name.clone())
                        .unwrap_or_else(|| "Plain stroke".to_string());
                    egui::ComboBox::from_id_salt("opt-brush")
                        .selected_text(brush_name)
                        .width(170.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(self.state.brush.is_none(), "Plain stroke")
                                .clicked()
                            {
                                self.state.brush = None;
                            }
                            for name in BrushStyle::PRESETS {
                                let selected = self
                                    .state
                                    .brush
                                    .as_ref()
                                    .map(|b| b.name == name)
                                    .unwrap_or(false);
                                if ui.selectable_label(selected, name).clicked() {
                                    self.state.brush = BrushStyle::builtin(name);
                                }
                            }
                        });
                    widgets::labeled_slider(
                        ui,
                        "Scale",
                        &mut self.state.stroke.width,
                        0.5..=64.0,
                        1,
                        " u",
                    );
                }
                Tool::Text => {
                    ui.label("Size");
                    ui.add(
                        egui::DragValue::new(&mut self.state.text_style.size)
                            .range(4.0..=500.0)
                            .speed(0.5),
                    );
                    ui.checkbox(&mut self.state.text_style.bold, "Bold");
                    ui.checkbox(&mut self.state.text_style.italic, "Italic");
                }
                Tool::Eyedropper => {
                    ui.label(RichText::new("Click an object to pick up its fill").weak());
                }
                Tool::Knife => {
                    ui.label(RichText::new("Click a closed path edge to cut it").weak());
                }
                Tool::Select | Tool::DirectSelect => {
                    ui.checkbox(&mut self.prefs.snap_guides, "Snap");
                    ui.checkbox(&mut self.state.show_bbox, "Bounds");
                    ui.checkbox(&mut self.state.show_anchors, "Anchors");
                }
                _ => {
                    ui.label(RichText::new("Wheel to zoom · Space or middle-drag to pan").weak());
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Fit")
                    .on_hover_text("Fit artboard (Ctrl+0)")
                    .clicked()
                {
                    self.state.fit_pending = true;
                }
                if ui
                    .button("100%")
                    .on_hover_text("Actual size (Ctrl+1)")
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
                egui::Grid::new("vec-tool-grid")
                    .num_columns(3)
                    .spacing([4.0, 4.0])
                    .show(ui, |ui| {
                        for (i, t) in crate::state::Tool::ALL.iter().enumerate() {
                            let tip = format!("{} ({})", t.name(), t.shortcut());
                            if widgets::tool_button(ui, t.icon(), &tip, self.state.tool == *t)
                                .clicked()
                            {
                                self.set_tool(*t);
                            }
                            if i % 3 == 2 {
                                ui.end_row();
                            }
                        }
                    });

                widgets::section(ui, "Fill & Stroke");
                self.color_well(ui, true);
                self.color_well(ui, false);

                widgets::section(ui, "Layers");
                self.layers_list(ui, 200.0);

                widgets::section(ui, "Brushes");
                self.brush_list(ui);

                widgets::section(ui, "Artboards");
                self.artboard_list(ui);
            });
    }

    /// Fill (or stroke) swatch plus its paint kind.
    fn color_well(&mut self, ui: &mut Ui, is_fill: bool) {
        let mut c = if is_fill {
            self.state.fill.average_color()
        } else {
            self.state.stroke.paint.average_color()
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(if is_fill { "Fill" } else { "Stroke" }).size(12.0));
            let mut c32 = color32(c);
            if ui.color_edit_button_srgba(&mut c32).changed() {
                c = from_color32(c32);
                if is_fill {
                    self.state.fill = PaintStyle::Solid(c);
                } else {
                    self.state.stroke.paint = PaintStyle::Solid(c);
                    self.state.stroke.width = self.state.stroke.width.max(1.0);
                }
                self.apply_paint_to_selection();
            }
            let kind = if is_fill {
                self.state.fill.kind_name()
            } else {
                self.state.stroke.paint.kind_name()
            };
            ui.label(RichText::new(kind).size(11.0).weak());
        });
        ui.horizontal(|ui| {
            if ui.small_button("None").clicked() {
                if is_fill {
                    self.state.fill = PaintStyle::None;
                } else {
                    self.state.stroke.paint = PaintStyle::None;
                }
                self.apply_paint_to_selection();
            }
            if ui.small_button("Linear").clicked() {
                let ab = self.artboard_rect();
                let from = Point::new(ab.x, ab.y);
                let to = Point::new(ab.max_x(), ab.y);
                if is_fill {
                    self.state.fill = self.state.fill.to_linear(from, to);
                } else {
                    self.state.stroke.paint = self.state.stroke.paint.to_linear(from, to);
                }
                self.apply_paint_to_selection();
            }
            if ui.small_button("Radial").clicked() {
                let ab = self.artboard_rect();
                let c = ab.center();
                let r = ab.w.min(ab.h) * 0.5;
                if is_fill {
                    self.state.fill = self.state.fill.to_radial(c, r);
                } else {
                    self.state.stroke.paint = self.state.stroke.paint.to_radial(c, r);
                }
                self.apply_paint_to_selection();
            }
            if !is_fill {
                let mut w = self.state.stroke.width;
                if ui
                    .add(
                        egui::DragValue::new(&mut w)
                            .range(0.0..=200.0)
                            .speed(0.2)
                            .suffix(" u"),
                    )
                    .changed()
                {
                    self.state.stroke.width = w;
                    self.apply_paint_to_selection();
                }
            }
        });
    }

    fn apply_paint_to_selection(&mut self) {
        let doc = &mut self.host.doc;
        let ids = doc.selected_ids();
        if ids.is_empty() {
            return;
        }
        let n = crate::ops::set_fill(doc, self.state.fill.clone());
        let m = crate::ops::set_stroke(
            doc,
            self.state.stroke.paint.clone(),
            self.state.stroke.width,
        );
        self.touch();
        self.state
            .notify(format!("Updated {n} fill / {m} stroke"), true);
    }

    /// Layers list, top object first, with visibility / lock toggles.
    fn layers_list(&mut self, ui: &mut Ui, height: f32) {
        let mut action: Option<LayerAction> = None;
        egui::ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let indices = self.host.doc.stack_indices();
                if indices.is_empty() {
                    ui.label(RichText::new("No objects yet — draw a shape with M or L").weak());
                }
                for idx in indices {
                    let (id, name, visible, locked, summary, is_sel) = {
                        let o = &self.host.doc.objects[idx];
                        (
                            o.id,
                            o.name.clone(),
                            o.visible,
                            o.locked,
                            crate::render::style_summary(&o.style),
                            self.host.doc.is_selected(o.id),
                        )
                    };
                    ui.horizontal(|ui| {
                        let vis = if visible {
                            solis_ui::icons::Icon::DOT_FILLED
                        } else {
                            solis_ui::icons::Icon::DOT_HOLLOW
                        };
                        if widgets::icon_button(ui, vis, "Toggle visibility", visible).clicked() {
                            action = Some(LayerAction::ToggleVisible(idx));
                        }
                        let lock = if locked {
                            solis_ui::icons::Icon::LOCK
                        } else {
                            solis_ui::icons::Icon::LOCK_OPEN
                        };
                        if widgets::icon_button(ui, lock, "Toggle lock", locked).clicked() {
                            action = Some(LayerAction::ToggleLocked(idx));
                        }
                        let label = RichText::new(format!("{name}  ·  {summary}")).size(12.0);
                        if ui.selectable_label(is_sel, label).clicked() {
                            action = Some(LayerAction::Select(id));
                        }
                    });
                }
            });
        match action {
            Some(LayerAction::Select(id)) => {
                self.host.doc.select_only(id);
            }
            Some(LayerAction::ToggleVisible(idx)) => {
                self.host.doc.objects[idx].visible = !self.host.doc.objects[idx].visible;
                self.touch();
            }
            Some(LayerAction::ToggleLocked(idx)) => {
                let now = !self.host.doc.objects[idx].locked;
                self.host.doc.objects[idx].locked = now;
                self.state
                    .notify(if now { "Locked" } else { "Unlocked" }, true);
            }
            None => {}
        }
    }

    /// List of built-in vector brushes. Clicking one becomes the active stroke brush.
    fn brush_list(&mut self, ui: &mut Ui) {
        for name in BrushStyle::PRESETS {
            let selected = self
                .state
                .brush
                .as_ref()
                .map(|b| b.name == name)
                .unwrap_or(false);
            let tip = match BrushStyle::builtin(name) {
                Some(b) => match b.kind {
                    BrushKind::Ribbon => "Ribbon: continuous tapered outline",
                    BrushKind::Scatter => "Scatter: randomised stamps along the stroke",
                    BrushKind::Calligraphic => "Calligraphic: flat angled nib",
                },
                None => "",
            };
            if ui
                .selectable_label(selected, name)
                .on_hover_text(tip)
                .clicked()
            {
                self.state.brush = BrushStyle::builtin(name);
                self.state.stroke.brush = self.state.brush.clone();
                let n = crate::ops::set_brush(&mut self.host.doc, self.state.brush.clone());
                if n > 0 {
                    self.touch();
                    self.state
                        .notify(format!("Applied {name} to {n} object(s)"), true);
                }
            }
        }
        if ui.button("Plain stroke (no brush)").clicked() {
            self.state.brush = None;
            self.state.stroke.brush = None;
            crate::ops::set_brush(&mut self.host.doc, None);
            self.touch();
        }
    }

    fn artboard_list(&mut self, ui: &mut Ui) {
        let active = self.host.doc.active_artboard;
        for (i, ab) in self.host.doc.artboards.iter().enumerate() {
            let label = format!("{}  {:.0}×{:.0}", ab.name, ab.width, ab.height);
            if ui.selectable_label(i == active, label).clicked() {
                self.host.doc.active_artboard = i;
                self.state.fit_pending = true;
                self.state.proof = None;
            }
        }
        let count = self.host.doc.artboards.len();
        ui.horizontal(|ui| {
            if ui.small_button("+ Add artboard").clicked() {
                let (w, h) = (self.host.doc.width, self.host.doc.height);
                let n = count + 1;
                self.checkpoint("Add Artboard");
                self.host
                    .doc
                    .artboards
                    .push(doc::Artboard::new(format!("Artboard {n}"), w, h));
                self.host.doc.active_artboard = n - 1;
                self.state.proof = None;
                self.after_edit("Added artboard");
            }
            if count > 1 && ui.small_button("− Remove").clicked() {
                self.checkpoint("Remove Artboard");
                let i = self.host.doc.active_artboard.min(count - 1);
                self.host.doc.artboards.remove(i);
                self.host.doc.active_artboard = i.saturating_sub(1);
                self.state.proof = None;
                self.after_edit("Removed artboard");
            }
        });
    }

    // ------------------------------------------------------------ right panel

    pub(crate) fn right_panel(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.properties(ui);
                widgets::section(ui, "Document");
                widgets::kv_row(ui, "Objects", &self.host.doc.objects.len().to_string());
                widgets::kv_row(
                    ui,
                    "Artboard",
                    &format!("{:.0} × {:.0}", self.host.doc.width, self.host.doc.height),
                );
                widgets::kv_row(ui, "Groups", &self.host.doc.groups.len().to_string());
                widgets::kv_row(ui, "Fill", self.state.fill.kind_name());
                widgets::kv_row(ui, "Stroke", self.state.stroke.paint.kind_name());
                widgets::kv_row(
                    ui,
                    "Render",
                    &format!("{} ms", self.state.last_composite_ms),
                );
                widgets::kv_row(
                    ui,
                    "Proof",
                    &format!("{} fps target", self.fps.round() as u32),
                );

                widgets::section(ui, "Histogram");
                if self.histogram.has_data() {
                    self.histogram.ui(ui);
                } else {
                    ui.label(RichText::new("Draw something to see a histogram").weak());
                }

                widgets::section(ui, "Navigator");
                if let Some(p) = self.proof().map(|s| s.thumbnail(180)) {
                    let tex_id = self.navigator_texture(ui.ctx(), &p);
                    if let Some(id) = tex_id {
                        let size =
                            egui::vec2(180.0, 180.0 * p.height as f32 / p.width.max(1) as f32);
                        ui.add(egui::Image::new((id, size)));
                    }
                }
                if ui.button("Refresh preview").clicked() {
                    self.refresh_histogram(ui.ctx());
                }
            });
    }

    /// Inspector for the active object (or the document when nothing is selected).
    fn properties(&mut self, ui: &mut Ui) {
        let Some(idx) = self.host.doc.objects.iter().position(|o| {
            self.host.doc.selection.contains(&o.id)
                || (self.host.doc.selection.is_empty()
                    && self.host.doc.active_object == idx_of(&self.host.doc, o.id))
        }) else {
            widgets::section(ui, "Properties");
            ui.label(RichText::new("Nothing selected — draw a shape to begin.").weak());
            return;
        };
        // Use the active object index directly when the doc has one.
        let idx = if idx < self.host.doc.objects.len() {
            idx
        } else {
            self.host.doc.active_object
        };
        if idx >= self.host.doc.objects.len() {
            return;
        }
        widgets::section(ui, "Properties");

        let mut changed = false;
        let mut selection_action: Option<String> = None;

        // --- name & identity
        let obj_id = self.host.doc.objects[idx].id;
        let mut name = self.host.doc.objects[idx].name.clone();
        ui.horizontal(|ui| {
            ui.label("Name");
            if ui
                .add(egui::TextEdit::singleline(&mut name).desired_width(160.0))
                .changed()
            {
                self.host.doc.objects[idx].name = name;
                changed = true;
            }
        });
        let kind = match &self.host.doc.objects[idx].live {
            Some(l) => l.kind_name(),
            None if self.host.doc.objects[idx].text.is_some() => "Type",
            None => "Path",
        };
        widgets::kv_row(ui, "Type", kind);
        widgets::kv_row(ui, "Object id", &obj_id.to_string());

        // --- live shape parameters
        let mut live_edit: Option<LiveShape> = None;
        if let Some(live) = self.host.doc.objects[idx].live.clone() {
            widgets::section(ui, &format!("{kind} parameters"));
            let mut l = live.clone();
            let before = format!("{l:?}");
            match &mut l {
                LiveShape::Rect { x, y, w, h, corner } => {
                    ui.horizontal(|ui| {
                        ui.label("X");
                        ui.add(egui::DragValue::new(x).speed(0.5));
                        ui.label("Y");
                        ui.add(egui::DragValue::new(y).speed(0.5));
                    });
                    ui.horizontal(|ui| {
                        ui.label("W");
                        ui.add(egui::DragValue::new(w).range(0.1..=100000.0).speed(0.5));
                        ui.label("H");
                        ui.add(egui::DragValue::new(h).range(0.1..=100000.0).speed(0.5));
                    });
                    widgets::labeled_slider(ui, "Corner", corner, 0.0..=200.0, 1, " u");
                }
                LiveShape::Ellipse { cx, cy, rx, ry } => {
                    ui.horizontal(|ui| {
                        ui.label("CX");
                        ui.add(egui::DragValue::new(cx).speed(0.5));
                        ui.label("CY");
                        ui.add(egui::DragValue::new(cy).speed(0.5));
                    });
                    ui.horizontal(|ui| {
                        ui.label("RX");
                        ui.add(egui::DragValue::new(rx).range(0.1..=100000.0).speed(0.5));
                        ui.label("RY");
                        ui.add(egui::DragValue::new(ry).range(0.1..=100000.0).speed(0.5));
                    });
                }
                LiveShape::Polygon {
                    cx,
                    cy,
                    r,
                    sides,
                    rotation,
                } => {
                    ui.horizontal(|ui| {
                        ui.label("CX");
                        ui.add(egui::DragValue::new(cx).speed(0.5));
                        ui.label("CY");
                        ui.add(egui::DragValue::new(cy).speed(0.5));
                    });
                    widgets::labeled_slider(ui, "Radius", r, 0.1..=10000.0, 1, " u");
                    let mut s = *sides as f32;
                    if widgets::labeled_slider(ui, "Sides", &mut s, 3.0..=64.0, 0, "") {
                        *sides = s.round().max(3.0) as u32;
                    }
                    widgets::labeled_slider(ui, "Rotation", rotation, -360.0..=360.0, 0, "°");
                }
                LiveShape::Star {
                    cx,
                    cy,
                    r_outer,
                    r_inner,
                    points,
                    rotation,
                } => {
                    ui.horizontal(|ui| {
                        ui.label("CX");
                        ui.add(egui::DragValue::new(cx).speed(0.5));
                        ui.label("CY");
                        ui.add(egui::DragValue::new(cy).speed(0.5));
                    });
                    widgets::labeled_slider(ui, "Outer", r_outer, 0.1..=10000.0, 1, " u");
                    widgets::labeled_slider(ui, "Inner", r_inner, 0.0..=10000.0, 1, " u");
                    let mut p = *points as f32;
                    if widgets::labeled_slider(ui, "Points", &mut p, 3.0..=64.0, 0, "") {
                        *points = p.round().max(3.0) as u32;
                    }
                    widgets::labeled_slider(ui, "Rotation", rotation, -360.0..=360.0, 0, "°");
                }
                LiveShape::Line { x0, y0, x1, y1 } => {
                    ui.horizontal(|ui| {
                        ui.label("X0");
                        ui.add(egui::DragValue::new(x0).speed(0.5));
                        ui.label("Y0");
                        ui.add(egui::DragValue::new(y0).speed(0.5));
                    });
                    ui.horizontal(|ui| {
                        ui.label("X1");
                        ui.add(egui::DragValue::new(x1).speed(0.5));
                        ui.label("Y1");
                        ui.add(egui::DragValue::new(y1).speed(0.5));
                    });
                }
                LiveShape::Spiral { cx, cy, r, turns } => {
                    ui.horizontal(|ui| {
                        ui.label("CX");
                        ui.add(egui::DragValue::new(cx).speed(0.5));
                        ui.label("CY");
                        ui.add(egui::DragValue::new(cy).speed(0.5));
                    });
                    widgets::labeled_slider(ui, "Radius", r, 0.1..=10000.0, 1, " u");
                    widgets::labeled_slider(ui, "Turns", turns, 0.5..=30.0, 1, "");
                }
                LiveShape::Arc {
                    cx,
                    cy,
                    rx,
                    ry,
                    start_deg,
                    sweep_deg,
                } => {
                    ui.horizontal(|ui| {
                        ui.label("CX");
                        ui.add(egui::DragValue::new(cx).speed(0.5));
                        ui.label("CY");
                        ui.add(egui::DragValue::new(cy).speed(0.5));
                    });
                    widgets::labeled_slider(ui, "RX", rx, 0.1..=10000.0, 1, " u");
                    widgets::labeled_slider(ui, "RY", ry, 0.1..=10000.0, 1, " u");
                    widgets::labeled_slider(ui, "Start", start_deg, -360.0..=360.0, 0, "°");
                    widgets::labeled_slider(ui, "Sweep", sweep_deg, -360.0..=360.0, 0, "°");
                }
            }
            if format!("{l:?}") != before {
                live_edit = Some(l);
            }
        }
        if let Some(l) = live_edit {
            if let Some(o) = self.host.doc.objects.get_mut(idx) {
                crate::ops::set_live_shape(o, l);
            }
            changed = true;
        }

        // --- type properties
        if self.host.doc.objects[idx].text.is_some() {
            widgets::section(ui, "Type");
            let mut t = self.host.doc.objects[idx].text.clone().unwrap();
            let before = (t.content.clone(), format!("{:?}", t.style), t.max_width);
            let mut content = t.content.clone();
            if ui
                .add(
                    egui::TextEdit::multiline(&mut content)
                        .desired_rows(2)
                        .desired_width(230.0),
                )
                .changed()
            {
                t.content = content;
            }
            ui.horizontal(|ui| {
                ui.label("Size");
                ui.add(
                    egui::DragValue::new(&mut t.style.size)
                        .range(4.0..=500.0)
                        .speed(0.5),
                );
                ui.checkbox(&mut t.style.bold, "B");
                ui.checkbox(&mut t.style.italic, "I");
            });
            ui.checkbox(&mut t.style.underline, "Underline").changed();
            ui.checkbox(&mut t.style.strikethrough, "Strikethrough");
            widgets::labeled_slider(
                ui,
                "Tracking",
                &mut t.style.letter_spacing,
                -5.0..=20.0,
                2,
                " u",
            );
            widgets::labeled_slider(
                ui,
                "Line height",
                &mut t.style.line_height,
                0.6..=3.0,
                2,
                "×",
            );
            widgets::labeled_slider(ui, "Wrap", &mut t.max_width, 0.0..=4000.0, 0, " u");
            egui::ComboBox::from_id_salt("type-align")
                .selected_text(format!("{:?}", t.style.align))
                .show_ui(ui, |ui| {
                    for a in [
                        solis_text::TextAlign::Left,
                        solis_text::TextAlign::Center,
                        solis_text::TextAlign::Right,
                    ] {
                        ui.selectable_value(&mut t.style.align, a, format!("{a:?}"));
                    }
                });
            let mut c32 = color32(t.style.color);
            if ui.color_edit_button_srgba(&mut c32).changed() {
                t.style.color = from_color32(c32);
            }
            if (t.content.clone(), format!("{:?}", t.style), t.max_width) != before {
                if let Some(o) = self.host.doc.objects.get_mut(idx) {
                    o.text = Some(t);
                    let fonts = self.fonts.clone();
                    crate::text::rebake_text_object(o, fonts.as_deref());
                }
                changed = true;
            }
            ui.horizontal(|ui| {
                if ui.button("Edit text…").clicked() {
                    selection_action = Some("obj.text.edit".into());
                }
                if ui.button("Type on path").clicked() {
                    selection_action = Some("obj.text.on_path".into());
                }
            });
        }

        // --- fill
        widgets::section(ui, "Appearance");
        let mut style = self.host.doc.objects[idx].style.clone();
        let before_style = format!("{style:?}");
        let is_fill_disabled = style.fill_disabled;
        ui.checkbox(&mut style.fill_disabled, "Fill");
        let mut fill_c = color32(style.fill.average_color());
        ui.horizontal(|ui| {
            ui.label("Fill colour");
            if ui.color_edit_button_srgba(&mut fill_c).changed() {
                style.fill = PaintStyle::Solid(from_color32(fill_c));
            }
            egui::ComboBox::from_id_salt("fill-kind")
                .selected_text(style.fill.kind_name())
                .width(130.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(!style.fill.is_gradient(), "Solid")
                        .clicked()
                        && !style.fill.is_gradient()
                    {
                        // already solid
                    }
                    if ui
                        .selectable_label(matches!(style.fill, PaintStyle::Solid(_)), "Solid")
                        .clicked()
                    {
                        style.fill = PaintStyle::Solid(style.fill.average_color());
                    }
                    if ui
                        .selectable_label(
                            matches!(style.fill, PaintStyle::Linear { .. }),
                            "Linear gradient",
                        )
                        .clicked()
                    {
                        let ab = self.artboard_rect();
                        style.fill = style
                            .fill
                            .to_linear(Point::new(ab.x, ab.y), Point::new(ab.max_x(), ab.y));
                    }
                    if ui
                        .selectable_label(
                            matches!(style.fill, PaintStyle::Radial { .. }),
                            "Radial gradient",
                        )
                        .clicked()
                    {
                        let ab = self.artboard_rect();
                        style.fill = style.fill.to_radial(ab.center(), ab.w.min(ab.h) * 0.5);
                    }
                });
        });
        if style.fill.is_gradient() {
            edit_gradient_stops(ui, &mut style.fill, "fill-stops");
        }

        ui.checkbox(&mut style.stroke.brush.is_some(), "Brush stroke");
        ui.horizontal(|ui| {
            let mut stroke_c = color32(style.stroke.paint.average_color());
            ui.label("Stroke");
            if ui.color_edit_button_srgba(&mut stroke_c).changed() {
                style.stroke.paint = PaintStyle::Solid(from_color32(stroke_c));
                style.stroke.width = style.stroke.width.max(1.0);
            }
            widgets::labeled_slider(ui, "W", &mut style.stroke.width, 0.0..=100.0, 2, " u");
        });
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("stroke-join")
                .selected_text(format!("{:?}", style.stroke.join))
                .width(90.0)
                .show_ui(ui, |ui| {
                    use solis_geom::stroke::LineJoin::*;
                    for j in [Miter, Round, Bevel] {
                        ui.selectable_value(&mut style.stroke.join, j, format!("{j:?}"));
                    }
                });
            egui::ComboBox::from_id_salt("stroke-cap")
                .selected_text(format!("{:?}", style.stroke.cap))
                .width(90.0)
                .show_ui(ui, |ui| {
                    use solis_geom::stroke::LineCap::*;
                    for c in [Butt, Round, Square] {
                        ui.selectable_value(&mut style.stroke.cap, c, format!("{c:?}"));
                    }
                });
        });
        let mut dash_str = style.stroke.dash_to_str();
        ui.horizontal(|ui| {
            ui.label("Dash");
            if ui
                .add(egui::TextEdit::singleline(&mut dash_str).desired_width(120.0))
                .changed()
            {
                style.stroke.dash = StrokePaint::dash_from_str(&dash_str);
            }
            for preset in ["", "4 2", "1 3", "8 4 1 4"] {
                let label = if preset.is_empty() { "Solid" } else { preset };
                if ui.small_button(label).clicked() {
                    style.stroke.dash = StrokePaint::dash_from_str(preset);
                    dash_str = style.stroke.dash_to_str();
                }
            }
        });
        if style.stroke.brush.is_some() {
            let mut brush = style
                .stroke
                .brush
                .clone()
                .unwrap_or_else(|| BrushStyle::builtin("Ink brush").unwrap());
            widgets::labeled_slider(ui, "Brush scale", &mut brush.scale, 0.1..=6.0, 2, "×");
            widgets::labeled_slider(ui, "Spacing", &mut brush.spacing, 0.02..=3.0, 2, "");
            widgets::labeled_slider(ui, "Scatter", &mut brush.scatter, 0.0..=1.5, 2, "");
            widgets::labeled_slider(
                ui,
                "Angle jitter",
                &mut brush.angle_jitter,
                0.0..=180.0,
                0,
                "°",
            );
            egui::ComboBox::from_id_salt("brush-kind")
                .selected_text(format!("{:?}", brush.kind))
                .width(130.0)
                .show_ui(ui, |ui| {
                    for k in [
                        BrushKind::Ribbon,
                        BrushKind::Scatter,
                        BrushKind::Calligraphic,
                    ] {
                        ui.selectable_value(&mut brush.kind, k, format!("{k:?}"));
                    }
                });
            style.stroke.brush = Some(brush);
        } else {
            style.stroke.brush = None;
        }

        widgets::labeled_slider(ui, "Opacity", &mut style.opacity, 0.0..=1.0, 2, "");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.host.doc.objects[idx].visible, "Visible");
            ui.checkbox(&mut self.host.doc.objects[idx].locked, "Locked");
        });
        if format!("{style:?}") != before_style {
            self.host.doc.objects[idx].style = style;
            changed = true;
        }
        let _ = is_fill_disabled;

        // --- transform
        widgets::section(ui, "Transform");
        let b = self.host.doc.objects[idx].bounds();
        widgets::kv_row(ui, "X", &format!("{:.2}", b.x));
        widgets::kv_row(ui, "Y", &format!("{:.2}", b.y));
        widgets::kv_row(ui, "W", &format!("{:.2}", b.w));
        widgets::kv_row(ui, "H", &format!("{:.2}", b.h));
        let m = self.host.doc.objects[idx].transform;
        widgets::kv_row(
            ui,
            "Rotation",
            &format!("{:.1}°", m.b.atan2(m.a).to_degrees()),
        );
        widgets::kv_row(
            ui,
            "Scale",
            &format!(
                "{:.2}, {:.2}",
                (m.a * m.a + m.b * m.b).sqrt(),
                (m.c * m.c + m.d * m.d).sqrt()
            ),
        );
        ui.horizontal(|ui| {
            if ui.small_button("Flip H").clicked() {
                selection_action = Some("obj.flip.h".into());
            }
            if ui.small_button("Flip V").clicked() {
                selection_action = Some("obj.flip.v".into());
            }
            if ui.small_button("Rotate 90").clicked() {
                selection_action = Some("obj.rotate.cw".into());
            }
        });
        if let Some(action) = selection_action {
            let ctx = ui.ctx().clone();
            self.dispatch(&action, &ctx);
        }
        if changed {
            self.touch();
        }
    }

    // ------------------------------------------------------------ status bar

    pub(crate) fn status_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.shell.status);
            if let Some(p) = self.state.cursor_doc {
                ui.separator();
                ui.label(RichText::new(format!("x {:.1}, y {:.1}", p.x, p.y)).monospace());
            } else {
                ui.separator();
                ui.label(RichText::new("off canvas").weak());
            }
            ui.separator();
            ui.label(format!("{:.0}%", self.canvas.zoom * 100.0));
            ui.separator();
            ui.label(format!("draw {} ms", self.state.last_composite_ms));
            ui.separator();
            ui.label(format!("{} obj", self.host.doc.objects.len()));
            if self.host.doc.selection.len() > 1 {
                ui.separator();
                ui.label(format!("{} selected", self.host.doc.selection.len()));
            }
            if let Some((msg, ok)) = self.state.notice_visible() {
                ui.separator();
                ui.label(RichText::new(msg).color(if *ok {
                    Color32::from_rgb(120, 220, 150)
                } else {
                    Color32::from_rgb(240, 170, 90)
                }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = self.host.document_name(state::DOC_EXT);
                let dirty = if self.host.dirty { " •" } else { "" };
                ui.label(RichText::new(format!("{name}{dirty}")).monospace());
                ui.separator();
                ui.label(
                    RichText::new(format!("{} {}", state::APP_NAME, state::APP_VERSION)).weak(),
                );
            });
        });
    }

    // ------------------------------------------------------------ helpers

    /// Upload a small preview surface and return its texture id.
    pub(crate) fn navigator_texture(
        &mut self,
        ctx: &egui::Context,
        surf: &solis_image::Surface,
    ) -> Option<egui::TextureId> {
        let rev = self.navigator_revision;
        let key = (rev, surf.width, surf.height);
        if self.navigator_key != Some(key) {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [surf.width as usize, surf.height as usize],
                &surf.data,
            );
            self.navigator_tex =
                Some(ctx.load_texture("vector-navigator", image, egui::TextureOptions::LINEAR));
            self.navigator_key = Some(key);
        }
        self.navigator_tex.as_ref().map(|t| t.id())
    }

    /// Handle every shell action, plus our custom menu keys.
    pub(crate) fn show_dialogs(&mut self, ctx: &egui::Context) {
        crate::dialogs::show(self, ctx);
    }
}

enum LayerAction {
    Select(u64),
    ToggleVisible(usize),
    ToggleLocked(usize),
}

fn idx_of(doc: &Document, id: u64) -> usize {
    doc.objects
        .iter()
        .position(|o| o.id == id)
        .unwrap_or(usize::MAX)
}

/// Gradient stop editor shared by the fill and stroke sections.
fn edit_gradient_stops(ui: &mut Ui, paint: &mut PaintStyle, salt: &str) {
    let Some(stops) = paint.stops_mut() else {
        return;
    };
    if stops.is_empty() {
        return;
    }
    let mut remove: Option<usize> = None;
    let count = stops.len();
    for (i, (pos, color)) in stops.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(format!("#{i}"));
            ui.add(
                egui::DragValue::new(pos)
                    .range(0.0..=1.0)
                    .speed(0.005)
                    .max_decimals(3),
            );
            let mut c = color32(*color);
            if ui.color_edit_button_srgba(&mut c).changed() {
                *color = from_color32(c);
            }
            if count > 2 && ui.small_button("×").clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        if i < stops.len() {
            stops.remove(i);
        }
    }
    if ui.button(format!("Add stop##{salt}")).clicked() {
        let last = stops.len() as f32;
        let pos = if last <= 1.0 {
            0.5
        } else {
            (last - 1.0) / last
        };
        let color = solis_image::paint::sample_stops(stops, pos);
        stops.push((pos, color));
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    if ui.button("Presets").clicked() {
        let a = stops[0].1;
        let b = stops[stops.len() - 1].1;
        *stops = vec![(0.0, a), (1.0, b)];
    }
}

pub(crate) fn color32(c: Rgba8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

pub(crate) fn from_color32(c: Color32) -> Rgba8 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba8::new(r, g, b, a)
}

/// Convert an object's style for the swatch preview.
pub(crate) fn style_swatch(style: &FillStroke) -> Color32 {
    color32(style.fill.average_color())
}
