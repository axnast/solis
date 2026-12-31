//! Modal dialogs for Solis Canvas: new document, image size, filter gallery,
//! adjustment layers, RAW develop, export, preferences and the plugin manager.

use crate::doc::LayerKind;
use crate::ops::FilterKind;
use crate::state::filter_presets;
use crate::ui::{CanvasApp, Dialog};
use egui::{Color32, RichText};
use solis_image::codec::Format;
use solis_ui::widgets;

impl CanvasApp {
    pub(crate) fn show_dialogs(&mut self, ctx: &egui::Context) {
        match self.dialog {
            Dialog::None => {}
            Dialog::NewDocument => self.dialog_new(ctx),
            Dialog::ImageSize => self.dialog_image_size(ctx, true),
            Dialog::CanvasSize => self.dialog_image_size(ctx, false),
            Dialog::FilterGallery => self.dialog_filter_gallery(ctx),
            Dialog::Adjustment => self.dialog_adjustment(ctx),
            Dialog::Develop => self.dialog_develop(ctx),
            Dialog::Export => self.dialog_export(ctx),
            Dialog::Preferences => self.dialog_preferences(ctx),
            Dialog::Plugins => self.dialog_plugins(ctx),
        }
        if self.show_limitations {
            let mut open = true;
            egui::Window::new("Known limitations of this build")
                .open(&mut open)
                .default_size([520.0, 380.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        for line in LIMITATIONS {
                            ui.label(format!("• {line}"));
                            ui.add_space(2.0);
                        }
                    });
                });
            self.show_limitations = open;
        }
    }

    fn dialog_new(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut create = false;
        egui::Window::new("New document")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Preset");
                ui.horizontal_wrapped(|ui| {
                    for (name, w, h) in PRESETS {
                        if ui.button(format!("{name}  {w}×{h}")).clicked() {
                            self.new_w = w;
                            self.new_h = h;
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Width");
                    ui.add(
                        egui::DragValue::new(&mut self.new_w)
                            .range(1..=16384)
                            .speed(1.0)
                            .suffix(" px"),
                    );
                    ui.label("Height");
                    ui.add(
                        egui::DragValue::new(&mut self.new_h)
                            .range(1..=16384)
                            .speed(1.0)
                            .suffix(" px"),
                    );
                });
                let megapixels = (self.new_w as f64 * self.new_h as f64 / 1_000_000.0) as f32;
                ui.label(
                    RichText::new(format!(
                        "{megapixels:.1} MP · ~{:.1} MB in memory",
                        megapixels * 4.0
                    ))
                    .weak(),
                );
                if self.new_w as u64 * self.new_h as u64 > 100_000_000 {
                    widgets::unavailable_notice(
                        ui,
                        "Documents above 100 MP are limited by available RAM",
                    );
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() {
                        create = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.dialog = Dialog::None;
                    }
                });
            });
        if create {
            self.new_document(self.new_w, self.new_h);
            self.dialog = Dialog::None;
        } else if !open {
            self.dialog = Dialog::None;
        }
    }

    fn dialog_image_size(&mut self, ctx: &egui::Context, resize: bool) {
        let title = if resize { "Image size" } else { "Canvas size" };
        let mut open = true;
        let mut apply = false;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                let (ow, oh) = (self.host.doc.width, self.host.doc.height);
                ui.label(format!("Current: {ow} × {oh} px"));
                ui.horizontal(|ui| {
                    ui.label("Width");
                    ui.add(
                        egui::DragValue::new(&mut self.resize_w)
                            .range(1..=16384)
                            .speed(1.0)
                            .suffix(" px"),
                    );
                    ui.label("Height");
                    ui.add(
                        egui::DragValue::new(&mut self.resize_h)
                            .range(1..=16384)
                            .speed(1.0)
                            .suffix(" px"),
                    );
                });
                ui.horizontal(|ui| {
                    if ui.small_button("Match original aspect").clicked() {
                        let ratio = oh as f32 / ow.max(1) as f32;
                        self.resize_h = ((self.resize_w as f32 * ratio).round() as u32).max(1);
                    }
                    if ui.small_button("50%").clicked() {
                        self.resize_w = (ow / 2).max(1);
                        self.resize_h = (oh / 2).max(1);
                    }
                    if ui.small_button("200%").clicked() {
                        self.resize_w = ow * 2;
                        self.resize_h = oh * 2;
                    }
                });
                if resize {
                    ui.label(
                        RichText::new(
                            "Resizing resamples all pixel layers with bicubic interpolation.",
                        )
                        .weak(),
                    );
                } else {
                    ui.label(
                        RichText::new(
                            "Canvas size pads or crops without scaling; content stays centred.",
                        )
                        .weak(),
                    );
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.dialog = Dialog::None;
                    }
                });
            });
        if apply {
            if resize {
                self.checkpoint("Image Size");
                if crate::ops::resize_document(
                    &mut self.host.doc,
                    self.resize_w,
                    self.resize_h,
                    solis_image::ops::Resample::Bicubic,
                ) {
                    self.after_edit(&format!("Resized to {}×{}", self.resize_w, self.resize_h));
                }
            } else {
                self.checkpoint("Canvas Size");
                if crate::ops::canvas_size(&mut self.host.doc, self.resize_w, self.resize_h) {
                    self.after_edit(&format!(
                        "Canvas resized to {}×{}",
                        self.resize_w, self.resize_h
                    ));
                }
            }
            self.dialog = Dialog::None;
        } else if !open {
            self.dialog = Dialog::None;
        }
    }

    fn dialog_filter_gallery(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Filter Gallery")
            .open(&mut open)
            .collapsible(false)
            .default_size([620.0, 460.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Filters").strong());
                        egui::ScrollArea::vertical()
                            .max_height(300.0)
                            .show(ui, |ui| {
                                for k in FilterKind::ALL {
                                    if ui
                                        .selectable_label(self.filter_kind == k, k.name())
                                        .clicked()
                                    {
                                        self.filter_kind = k;
                                        self.filter_amount = k.default_amount();
                                    }
                                }
                            });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.label(RichText::new("Presets").strong());
                        for p in filter_presets() {
                            if ui.button(p.name).clicked() {
                                self.filter_kind = p.kind;
                                self.filter_amount = p.amount;
                            }
                        }
                    });
                });
                ui.separator();
                let (min, max) = self.filter_kind.amount_range();
                ui.label(RichText::new(self.filter_kind.name()).heading());
                widgets::labeled_slider(ui, "Amount", &mut self.filter_amount, min..=max, 2, "");
                ui.label(
                    RichText::new(
                        "The filter is applied to the active layer, clipped to the selection.",
                    )
                    .weak(),
                );
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply = true;
                    }
                    if ui.button("Close").clicked() {
                        self.dialog = Dialog::None;
                    }
                });
            });
        if apply {
            self.apply_filter(self.filter_kind, self.filter_amount);
        } else if !open {
            self.dialog = Dialog::None;
        }
    }

    fn dialog_adjustment(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Adjustment")
            .open(&mut open)
            .collapsible(false)
            .default_size([520.0, 520.0])
            .show(ctx, |ui| {
                ui.label("Edit the active adjustment layer. Changes are previewed live.");
                egui::ScrollArea::vertical()
                    .max_height(420.0)
                    .show(ui, |ui| {
                        if crate::panels::adjustment_controls(ui, &mut self.adjust_target) {
                            // live preview handled below
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.dialog = Dialog::None;
                    }
                });
            });
        if apply {
            self.checkpoint("Edit Adjustment");
            if let Some(l) = self.host.doc.layers.get_mut(self.host.doc.active_layer) {
                if let LayerKind::Adjustment(a) = &mut l.kind {
                    **a = self.adjust_target;
                    self.after_edit("Adjustment updated");
                } else {
                    self.state
                        .notify("Active layer is not an adjustment layer", false);
                }
            }
            self.dialog = Dialog::None;
        } else if !open {
            self.dialog = Dialog::None;
        }
    }

    fn dialog_develop(&mut self, ctx: &egui::Context) {
        let Some(path) = self.develop_path.clone() else {
            self.dialog = Dialog::None;
            return;
        };
        let mut open = true;
        let mut import = false;
        egui::Window::new("Camera RAW develop").open(&mut open).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.label(RichText::new(path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()).strong());
            widgets::labeled_slider(ui, "Exposure", &mut self.develop_exposure, -3.0..=3.0, 2, " EV");
            widgets::labeled_slider(ui, "Temperature", &mut self.develop_temp, -1.0..=1.0, 2, "");
            widgets::labeled_slider(ui, "Tint", &mut self.develop_tint, -1.0..=1.0, 2, "");
            ui.label(RichText::new("Bilinear demosaic with as-shot white balance. A full Adobe Camera Raw replacement this is not.").weak());
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Develop into new document").clicked() {
                    import = true;
                }
                if ui.button("Cancel").clicked() {
                    self.dialog = Dialog::None;
                }
            });
        });
        if import {
            match std::fs::read(&path)
                .map_err(|e| e.to_string())
                .and_then(|b| solis_image::raw::decode_raw(&b).map_err(|e| e.to_string()))
            {
                Ok(raw) => {
                    let surf =
                        raw.develop(self.develop_exposure, self.develop_temp, self.develop_tint);
                    self.checkpoint("Develop RAW");
                    self.host.doc = crate::doc::Document::new(surf.width, surf.height);
                    self.host.doc.layers.clear();
                    let id = self.host.doc.alloc_id();
                    let name = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "RAW".into());
                    self.host
                        .doc
                        .layers
                        .push(crate::doc::Layer::raster(id, &name, surf));
                    self.resize_w = self.host.doc.width;
                    self.resize_h = self.host.doc.height;
                    self.state.fit_pending = true;
                    self.after_edit(&format!(
                        "Developed {name} ({} · ISO {})",
                        raw.camera, raw.iso
                    ));
                }
                Err(e) => self.state.notify(format!("RAW decode failed: {e}"), false),
            }
            self.dialog = Dialog::None;
        } else if !open {
            self.dialog = Dialog::None;
        }
    }

    fn dialog_export(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut go = false;
        egui::Window::new("Export image")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size([460.0, 300.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("File");
                    ui.add(egui::TextEdit::singleline(&mut self.export_path).desired_width(280.0));
                    if ui.button("Browse…").clicked() {
                        if let Some(p) = solis_ui::project::pick_save(
                            "Export image",
                            &self.export_path,
                            &[("Image", &["png", "jpg", "tiff", "webp"])],
                        ) {
                            self.export_path = p.to_string_lossy().to_string();
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Format");
                    for (label, f) in [
                        ("PNG", Format::Png),
                        ("JPEG", Format::Jpeg),
                        ("TIFF", Format::Tiff),
                        ("WebP", Format::WebP),
                    ] {
                        if ui
                            .selectable_label(self.export_format == f, label)
                            .clicked()
                        {
                            self.export_format = f;
                        }
                    }
                });
                if matches!(self.export_format, Format::Jpeg | Format::WebP) {
                    ui.label("Quality");
                    ui.add(egui::Slider::new(&mut self.export_quality, 10..=100));
                }
                ui.horizontal(|ui| {
                    ui.label("Scale");
                    for (label, s) in [("100%", 1.0f32), ("50%", 0.5), ("25%", 0.25)] {
                        if ui
                            .selectable_label((self.export_scale - s).abs() < 1e-3, label)
                            .clicked()
                        {
                            self.export_scale = s;
                        }
                    }
                });
                ui.label(
                    RichText::new("Export flattens all visible layers at full resolution.").weak(),
                );
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Export").clicked() {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.dialog = Dialog::None;
                    }
                });
            });
        if go {
            let mut path = std::path::PathBuf::from(self.export_path.trim());
            if path.extension().is_none() {
                path.set_extension(self.export_format.extension());
            }
            let quality = self.export_quality;
            self.run_export(path, self.export_format, quality, self.export_scale);
        } else if !open {
            self.dialog = Dialog::None;
        }
    }

    fn dialog_preferences(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new("Preferences")
            .open(&mut open)
            .collapsible(false)
            .default_size([480.0, 420.0])
            .show(ctx, |ui| {
                widgets::section(ui, "Performance");
                ui.label("Preview pixel budget");
                ui.add(
                    egui::Slider::new(&mut self.prefs.preview_pixels, 250_000..=32_000_000)
                        .logarithmic(true)
                        .suffix(" px"),
                );
                ui.label(
                    RichText::new(
                        "Lower values composite a smaller proof on screen and use less memory.",
                    )
                    .weak(),
                );
                ui.checkbox(
                    &mut self.prefs.checkerboard,
                    "Checkerboard behind transparency",
                );
                ui.checkbox(&mut self.prefs.rulers, "Show rulers");
                ui.checkbox(&mut self.prefs.brush_cursor, "Show brush cursor");
                widgets::section(ui, "Editing");
                ui.label("Undo history depth");
                ui.add(egui::Slider::new(&mut self.prefs.undo_depth, 4..=200));
                ui.label("Autosave interval (minutes, 0 = off)");
                ui.add(egui::Slider::new(&mut self.prefs.autosave_minutes, 0..=30));
                widgets::labeled_slider(
                    ui,
                    "Magic wand tolerance",
                    &mut self.prefs.wand_tolerance,
                    0.0..=1.0,
                    2,
                    "",
                );
                ui.label("Default feather radius (px)");
                ui.add(egui::Slider::new(&mut self.prefs.feather, 0..=64));
                widgets::section(ui, "Export");
                let mut q = self.prefs.export_quality as f32;
                if widgets::labeled_slider(ui, "JPEG/WebP quality", &mut q, 10.0..=100.0, 0, "") {
                    self.prefs.export_quality = q.round() as u8;
                }
                ui.separator();
                if ui.button("Save preferences").clicked() {
                    self.prefs.write_into(&mut self.host.settings);
                    let _ = solis_core::settings::save_settings(
                        &self.host.settings_path,
                        &self.host.settings,
                    );
                    self.host.autosave_interval_ms = self.prefs.autosave_minutes as u64 * 60_000;
                    self.host.undo = solis_core::undo::UndoHistory::new(
                        self.prefs.undo_depth.max(4) as usize,
                        256 * 1024 * 1024,
                    );
                    self.canvas.checkerboard = self.prefs.checkerboard;
                    self.state.notify("Preferences saved", true);
                    self.dialog = Dialog::None;
                }
            });
        if !open {
            self.dialog = Dialog::None;
        }
    }

    fn dialog_plugins(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut run_idx: Option<usize> = None;
        egui::Window::new("Plugin Manager").open(&mut open).collapsible(false).default_size([560.0, 420.0]).show(ctx, |ui| {
            ui.label(RichText::new("Plugins are sandboxed WebAssembly filters. They run offline and cannot read or write files.").weak());
            ui.horizontal(|ui| {
                if ui.button("Rescan").clicked() {
                    if let Some(reg) = &mut self.registry {
                        reg.scan();
                    }
                }
                if ui.button("Install from folder…").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Choose a plugin folder (plugin.json + .wasm)").pick_folder() {
                        if let Some(reg) = &mut self.registry {
                            match reg.install_from_dir(&dir) {
                                Ok(id) => {
                                    reg.scan();
                                    self.state.notify(format!("Installed {id}"), true);
                                }
                                Err(e) => self.state.notify(format!("Install failed: {e}"), false),
                            }
                        }
                    }
                }
            });
            ui.separator();
            let Some(reg) = self.registry.as_ref() else {
                ui.label("Plugin registry not initialised yet.");
                return;
            };
            let roots = reg.roots.clone();
            if reg.plugins.is_empty() {
                ui.label(RichText::new("No plugins installed. Put a folder with plugin.json and a .wasm file in the Solis Canvas plugins directory.").italics());
                ui.label(RichText::new(format!("Search path: {roots:?}")).weak());
                return;
            }
            // Snapshot what we need so the UI closure can mutate app state freely.
            struct PluginRow {
                name: String,
                version: String,
                id: String,
                description: String,
                error: Option<String>,
                enabled: bool,
                params: Vec<(String, f32, f32, f32)>,
            }
            let rows: Vec<PluginRow> = reg
                .plugins
                .iter()
                .map(|p| PluginRow {
                    name: p.manifest.name.clone(),
                    version: p.manifest.version.clone(),
                    id: p.manifest.id.clone(),
                    description: p.manifest.description.clone(),
                    error: p.error.clone(),
                    enabled: p.enabled,
                    params: p
                        .manifest
                        .params
                        .iter()
                        .map(|q| (q.label.clone(), q.min, q.max, q.default))
                        .collect(),
                })
                .collect();
            if self.plugin_params.len() < rows.len() {
                self.plugin_params.resize_with(rows.len(), Vec::new);
            }
            for (i, row) in rows.iter().enumerate() {
                if self.plugin_params[i].len() != row.params.len() {
                    self.plugin_params[i] = row.params.iter().map(|q| q.3).collect();
                }
                let mut toggle: Option<bool> = None;
                ui.group(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&row.name).strong());
                        ui.label(RichText::new(format!("v{}", row.version)).weak());
                        ui.label(RichText::new(format!("[{}]", row.id)).monospace());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut enabled = row.enabled;
                            if ui.checkbox(&mut enabled, "Enabled").changed() {
                                toggle = Some(enabled);
                            }
                        });
                    });
                    if !row.description.is_empty() {
                        ui.label(&row.description);
                    }
                    if let Some(err) = &row.error {
                        ui.label(RichText::new(format!("Load error: {err}")).color(Color32::from_rgb(240, 160, 90)));
                    }
                    ui.horizontal_wrapped(|ui| {
                        for (pi, param) in row.params.iter().enumerate() {
                            ui.label(&param.0);
                            let v = &mut self.plugin_params[i][pi];
                            ui.add(egui::Slider::new(v, param.1..=param.2));
                        }
                    });
                    if ui.button("Apply as new layer").clicked() {
                        run_idx = Some(i);
                    }
                });
                if let Some(enabled) = toggle {
                    if let Some(reg) = &mut self.registry {
                        let _ = reg.set_enabled(&row.id, enabled);
                    }
                }
            }
        });
        if let Some(i) = run_idx {
            self.run_plugin_filter_index(i);
        }
        if !open {
            self.dialog = Dialog::None;
        }
    }
}

/// Presets offered in the New Document dialog.
pub const PRESETS: [(&str, u32, u32); 8] = [
    ("Full HD", 1920, 1080),
    ("4K UHD", 3840, 2160),
    ("Square", 1080, 1080),
    ("Story", 1080, 1920),
    ("A4 @ 300 dpi", 2480, 3508),
    ("Letter @ 300 dpi", 2550, 3300),
    ("Web hero", 1600, 600),
    ("Icon", 512, 512),
];

/// Honest list of what this build does not do, shown from Extras > Known Limitations.
pub const LIMITATIONS: [&str; 12] = [
    "PSD import reads pixel layers, names, offsets, opacity, visibility and blend modes; it does not import PSD text layers, layer effects, smart objects or adjustment layers.",
    "PSD export writes 8-bit uncompressed RGB(A) layers; it does not write text, effects or smart objects.",
    "No SVG import or export yet.",
    "No ICC profile colour management: the working space is sRGB; CMYK separation is a formula, not a press profile.",
    "Camera RAW demosaic is bilinear; highlights and noise reduction are basic compared with Adobe Camera Raw.",
    "Video features are not part of this application (see the planned Solis Motion).",
    "The Histogram is computed from the on-screen proof, not full-resolution data.",
    "The Polygonal Lasso, Pen and Shape tools create filled vector layers; there is no live Bézier handle editing yet.",
    "Layer groups apply to a single contiguous run of layers; nested groups are not supported.",
    "Smart filters, layer styles, 3D, video timelines and generative fill are not implemented.",
    "Plugins are sandboxed WebAssembly filters only; they cannot access the filesystem or network.",
    "There is no scripting console in this build.",
];

impl CanvasApp {
    /// Apply plugin `idx` using the parameter values currently in the dialog.
    pub(crate) fn run_plugin_filter_index(&mut self, idx: usize) {
        let Some(reg) = self.registry.as_ref() else {
            return;
        };
        let Some(installed) = reg.plugins.get(idx) else {
            return;
        };
        let name = installed.manifest.name.clone();
        if !installed.enabled {
            self.state.notify(format!("{name} is disabled"), false);
            return;
        }
        let params = self
            .plugin_params
            .get(idx)
            .filter(|v| v.len() == installed.manifest.params.len())
            .cloned()
            .unwrap_or_else(|| {
                installed
                    .manifest
                    .params
                    .iter()
                    .map(|p| p.default)
                    .collect()
            });
        match installed.load() {
            Ok(plugin) => {
                self.checkpoint(&format!("Plugin {name}"));
                match crate::ops::plugin_filter_active(&mut self.host.doc, &plugin, &params) {
                    Ok(()) => {
                        self.after_edit(&format!("Applied plugin {name}"));
                        self.dialog = Dialog::None;
                    }
                    Err(e) => {
                        self.host.undo();
                        self.state.notify(format!("Plugin failed: {e}"), false);
                    }
                }
            }
            Err(e) => self
                .state
                .notify(format!("Could not load {name}: {e}"), false),
        }
    }
}
