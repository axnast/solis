//! Modal dialogs: new document, document setup, text editing, gradient editor,
//! brush library, export (SVG/PDF/raster), preferences and the honest limitations list.

use crate::doc::{self, Artboard, BrushStyle, PaintStyle, StrokePaint, VectorObject};
use crate::state::{Prefs, Tool};
use crate::ui::{Dialog, VectorApp};
use egui::{Color32, RichText, Ui};
use solis_color::Rgba8;
use solis_geom::{Path, Point, Rect};
use solis_image::codec::Format;
use solis_ui::widgets;
use std::path::PathBuf;

/// Standard artboard presets shown in the New Document dialog.
pub const PRESETS: [(&str, f32, f32); 8] = [
    ("A4 portrait (72 dpi)", 595.0, 842.0),
    ("A4 landscape", 842.0, 595.0),
    ("US Letter", 612.0, 792.0),
    ("Square 1080", 1080.0, 1080.0),
    ("Web 1440", 1440.0, 900.0),
    ("Story 1080×1920", 1080.0, 1920.0),
    ("Business card", 252.0, 144.0),
    ("Poster A2", 1191.0, 1684.0),
];

/// Every known limitation, shown in Extras > Known Limitations.
pub const LIMITATIONS: [(&str, &str); 12] = [
    ("SVG import", "Reading SVG files is not implemented. Only SVG export is available."),
    ("AI / EPS import", "Adobe Illustrator and EPS files cannot be opened."),
    ("PSD import", "Layered Photoshop files are not read into the vector model."),
    ("Live effects", "No live drop shadow, blur, or envelope warp. Outline and expand convert to geometry instead."),
    ("Mesh gradients", "Only linear and radial gradients with linear stop interpolation."),
    ("Pattern brushes", "Brushes are ribbon, scatter and calligraphic only; no artwork or pattern brushes."),
    ("Symbols & instances", "No symbol library or instance overrides."),
    ("3D", "No 3D extrude or revolve effects."),
    ("Colour management", "Working space is sRGB only. No ICC profiles, CMYK or spot colours."),
    ("PDF export", "Gradients are flattened to their average solid colour. No transparency groups, no fonts embedded (text is outlined)."),
    ("Plugins", "Solis Vector does not load plugins, even though the ecosystem provides a sandboxed plugin host."),
    ("Multi-artboard export", "Export writes the active artboard only."),
];

pub fn show(app: &mut VectorApp, ctx: &egui::Context) {
    show_new_document(app, ctx);
    show_setup(app, ctx);
    show_text_edit(app, ctx);
    show_gradients(app, ctx);
    show_brushes(app, ctx);
    show_export(app, ctx);
    show_export_svg(app, ctx);
    show_export_pdf(app, ctx);
    show_prefs(app, ctx);
    show_limitations(app, ctx);
}

fn show_new_document(app: &mut VectorApp, ctx: &egui::Context) {
    if app.dialog != Dialog::NewDocument {
        return;
    }
    let mut open = true;
    let mut create = false;
    egui::Window::new("New document")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(340.0)
        .show(ctx, |ui| {
            ui.label("Preset");
            egui::ComboBox::from_id_salt("new-preset")
                .selected_text(PRESETS[app.preset_index.min(PRESETS.len() - 1)].0)
                .width(280.0)
                .show_ui(ui, |ui| {
                    for (i, (name, _, _)) in PRESETS.iter().enumerate() {
                        if ui.selectable_label(app.preset_index == i, *name).clicked() {
                            app.preset_index = i;
                            app.new_w = PRESETS[i].1;
                            app.new_h = PRESETS[i].2;
                        }
                    }
                });
            ui.horizontal(|ui| {
                ui.label("Width");
                ui.add(
                    egui::DragValue::new(&mut app.new_w)
                        .range(1.0..=20000.0)
                        .speed(1.0)
                        .suffix(" u"),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Height");
                ui.add(
                    egui::DragValue::new(&mut app.new_h)
                        .range(1.0..=20000.0)
                        .speed(1.0)
                        .suffix(" u"),
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Create").clicked() {
                    create = true;
                }
                if ui.button("Cancel").clicked() {
                    app.dialog = Dialog::None;
                }
            });
        });
    if create {
        app.new_document(app.new_w, app.new_h);
        app.dialog = Dialog::None;
    } else if !open {
        app.dialog = Dialog::None;
    }
}

fn show_setup(app: &mut VectorApp, ctx: &egui::Context) {
    if app.dialog != Dialog::DocumentSetup {
        return;
    }
    let mut open = true;
    egui::Window::new("Document setup")
        .open(&mut open)
        .collapsible(false)
        .default_width(320.0)
        .show(ctx, |ui| {
            let i = app
                .host
                .doc
                .active_artboard
                .min(app.host.doc.artboards.len().saturating_sub(1));
            let mut changed = false;
            if let Some(ab) = app.host.doc.artboards.get_mut(i) {
                ui.horizontal(|ui| {
                    ui.label("Name");
                    changed |= ui.text_edit_singleline(&mut ab.name).changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Width");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut ab.width)
                                .range(1.0..=20000.0)
                                .speed(1.0),
                        )
                        .changed();
                    ui.label("Height");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut ab.height)
                                .range(1.0..=20000.0)
                                .speed(1.0),
                        )
                        .changed();
                });
                let mut c = crate::panels::color32(ab.background);
                ui.horizontal(|ui| {
                    ui.label("Background");
                    if ui.color_edit_button_srgba(&mut c).changed() {
                        ab.background = crate::panels::from_color32(c);
                        changed = true;
                    }
                    if ui.small_button("Transparent").clicked() {
                        ab.background = Rgba8::TRANSPARENT;
                        changed = true;
                    }
                });
            }
            if changed {
                let (w, h) = {
                    let ab = &app.host.doc.artboards[i];
                    (ab.width, ab.height)
                };
                app.host.doc.width = w;
                app.host.doc.height = h;
                app.state.proof = None;
                app.state.fit_pending = true;
                app.touch();
            }
            ui.separator();
            widgets::kv_row(ui, "Objects", &app.host.doc.objects.len().to_string());
            widgets::kv_row(ui, "Artboards", &app.host.doc.artboards.len().to_string());
            widgets::kv_row(ui, "Next id", &app.host.doc.next_id.to_string());
        });
    if !open {
        app.dialog = Dialog::None;
    }
}

fn show_text_edit(app: &mut VectorApp, ctx: &egui::Context) {
    if app.dialog != Dialog::TextEdit {
        return;
    }
    let mut open = true;
    let mut commit = false;
    egui::Window::new("Edit type")
        .open(&mut open)
        .collapsible(false)
        .default_width(420.0)
        .show(ctx, |ui| {
            ui.label(RichText::new("Text content").size(12.0));
            let mut buf = app.text_buffer.clone();
            if ui
                .add(
                    egui::TextEdit::multiline(&mut buf)
                        .desired_rows(5)
                        .desired_width(400.0),
                )
                .changed()
            {
                app.text_buffer = buf;
            }
            // Font family picker plus style controls for the target object.
            if let Some(id) = app.text_target {
                if let Some(i) = app.host.doc.objects.iter().position(|o| o.id == id) {
                    let mut style = app.host.doc.objects[i]
                        .text
                        .as_ref()
                        .map(|t| t.style.clone())
                        .unwrap_or_default();
                    let mut max_w = app.host.doc.objects[i]
                        .text
                        .as_ref()
                        .map(|t| t.max_width)
                        .unwrap_or(0.0);
                    ui.horizontal(|ui| {
                        ui.label("Font");
                        egui::ComboBox::from_id_salt("font-family")
                            .selected_text(style.family.clone())
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for fam in crate::text::family_list(app.fonts_ref())
                                    .into_iter()
                                    .take(120)
                                {
                                    ui.selectable_value(&mut style.family, fam.clone(), fam);
                                }
                            });
                        ui.label("Size");
                        ui.add(
                            egui::DragValue::new(&mut style.size)
                                .range(4.0..=500.0)
                                .speed(0.5),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut style.bold, "Bold");
                        ui.checkbox(&mut style.italic, "Italic");
                        ui.checkbox(&mut style.underline, "Underline");
                        ui.checkbox(&mut style.strikethrough, "Strike");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tracking");
                        ui.add(
                            egui::DragValue::new(&mut style.letter_spacing)
                                .range(-5.0..=20.0)
                                .speed(0.05),
                        );
                        ui.label("Line height");
                        ui.add(
                            egui::DragValue::new(&mut style.line_height)
                                .range(0.6..=3.0)
                                .speed(0.01),
                        );
                        ui.label("Wrap");
                        ui.add(
                            egui::DragValue::new(&mut max_w)
                                .range(0.0..=4000.0)
                                .speed(1.0),
                        );
                    });
                    egui::ComboBox::from_id_salt("text-align")
                        .selected_text(format!("{:?}", style.align))
                        .show_ui(ui, |ui| {
                            for a in [
                                solis_text::TextAlign::Left,
                                solis_text::TextAlign::Center,
                                solis_text::TextAlign::Right,
                            ] {
                                ui.selectable_value(&mut style.align, a, format!("{a:?}"));
                            }
                        });
                    if let Some(t) = app.host.doc.objects[i].text.as_mut() {
                        t.style = style;
                        t.max_width = max_w;
                    }
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Apply").clicked() {
                    commit = true;
                }
                if ui.button("Cancel").clicked() {
                    app.dialog = Dialog::None;
                }
            });
        });
    if commit {
        if let Some(id) = app.text_target {
            if let Some(i) = app.host.doc.objects.iter().position(|o| o.id == id) {
                app.checkpoint("Edit Type");
                if let Some(t) = app.host.doc.objects[i].text.as_mut() {
                    t.content = app.text_buffer.clone();
                }
                let fonts = app.fonts.clone();
                crate::text::rebake_text_object(&mut app.host.doc.objects[i], fonts.as_deref());
                app.after_edit("Type updated");
            }
        }
        app.dialog = Dialog::None;
    } else if !open {
        app.dialog = Dialog::None;
    }
}

fn show_gradients(app: &mut VectorApp, ctx: &egui::Context) {
    if app.dialog != Dialog::Gradients {
        return;
    }
    let mut open = true;
    egui::Window::new("Gradients")
        .open(&mut open)
        .default_width(360.0)
        .show(ctx, |ui| {
            let ab = app.host.doc.artboard().rect();
            ui.label(RichText::new("Presets apply to the selected objects' fills.").weak());
            let presets: [(&str, Rgba8, Rgba8); 6] = [
                (
                    "Sunset",
                    Rgba8::new(255, 122, 89, 255),
                    Rgba8::new(255, 214, 122, 255),
                ),
                (
                    "Ocean",
                    Rgba8::new(23, 92, 186, 255),
                    Rgba8::new(126, 220, 226, 255),
                ),
                ("Mono", Rgba8::BLACK, Rgba8::WHITE),
                (
                    "Candy",
                    Rgba8::new(214, 84, 191, 255),
                    Rgba8::new(122, 196, 255, 255),
                ),
                (
                    "Forest",
                    Rgba8::new(26, 92, 60, 255),
                    Rgba8::new(168, 208, 96, 255),
                ),
                (
                    "Steel",
                    Rgba8::new(72, 78, 92, 255),
                    Rgba8::new(198, 206, 218, 255),
                ),
            ];
            for (name, a, b) in presets {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(120.0, 16.0), egui::Sense::hover());
                    let p = ui.painter();
                    let mut mesh = egui::Mesh::default();
                    let l = crate::panels::color32(a);
                    let r = crate::panels::color32(b);
                    mesh.colored_vertex(rect.left_top(), l);
                    mesh.colored_vertex(rect.right_top(), r);
                    mesh.colored_vertex(rect.left_bottom(), l);
                    mesh.colored_vertex(rect.right_bottom(), r);
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(2, 1, 3);
                    p.add(egui::Shape::mesh(mesh));
                    p.rect_stroke(
                        rect,
                        2.0,
                        egui::Stroke::new(1.0, Color32::from_white_alpha(40)),
                        egui::StrokeKind::Inside,
                    );
                    if ui.button(format!("Fill · {name}")).clicked() {
                        app.state.fill = PaintStyle::Linear {
                            from: Point::new(ab.x, ab.y),
                            to: Point::new(ab.max_x(), ab.y),
                            stops: vec![(0.0, a), (1.0, b)],
                        };
                        let n = crate::ops::set_fill(&mut app.host.doc, app.state.fill.clone());
                        app.touch();
                        app.state
                            .notify(format!("Gradient applied to {n} object(s)"), true);
                    }
                    if ui.button(format!("Stroke · {name}")).clicked() {
                        app.state.stroke.paint = PaintStyle::Linear {
                            from: Point::new(ab.x, ab.y),
                            to: Point::new(ab.max_x(), ab.y),
                            stops: vec![(0.0, a), (1.0, b)],
                        };
                        if app.state.stroke.width <= 0.0 {
                            app.state.stroke.width = 4.0;
                        }
                        let n = crate::ops::set_stroke(
                            &mut app.host.doc,
                            app.state.stroke.paint.clone(),
                            app.state.stroke.width,
                        );
                        app.touch();
                        app.state
                            .notify(format!("Stroke gradient on {n} object(s)"), true);
                    }
                });
            }
            ui.separator();
            ui.label(RichText::new("Radial").strong());
            if ui.button("Apply radial centred on each object").clicked() {
                let ids = app.host.doc.selected_ids();
                let mut n = 0;
                for o in app
                    .host
                    .doc
                    .objects
                    .iter_mut()
                    .filter(|o| ids.contains(&o.id))
                {
                    if let Some(b) = Some(o.bounds()) {
                        let (a, c) = match &o.style.fill {
                            PaintStyle::Linear { stops, .. } | PaintStyle::Radial { stops, .. } => {
                                (
                                    stops.first().map(|s| s.1).unwrap_or(Rgba8::BLACK),
                                    stops.last().map(|s| s.1).unwrap_or(Rgba8::WHITE),
                                )
                            }
                            PaintStyle::Solid(col) => (*col, *col),
                            PaintStyle::None => (Rgba8::BLACK, Rgba8::WHITE),
                        };
                        o.style.fill = PaintStyle::Radial {
                            center: b.center(),
                            radius: b.w.max(b.h) * 0.5,
                            stops: vec![(0.0, a), (1.0, c)],
                        };
                        o.style.fill_disabled = false;
                        n += 1;
                    }
                }
                app.touch();
                app.state
                    .notify(format!("Radial gradient on {n} object(s)"), true);
            }
        });
    if !open {
        app.dialog = Dialog::None;
    }
}

fn show_brushes(app: &mut VectorApp, ctx: &egui::Context) {
    if app.dialog != Dialog::BrushLibrary {
        return;
    }
    let mut open = true;
    egui::Window::new("Brush library")
        .open(&mut open)
        .default_width(420.0)
        .show(ctx, |ui| {
            ui.label(RichText::new("Vector brushes replace a plain stroke with geometry.").weak());
            for name in BrushStyle::PRESETS {
                let Some(mut b) = BrushStyle::builtin(name) else {
                    continue;
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).strong());
                    ui.label(RichText::new(format!("{:?}", b.kind)).weak().size(11.0));
                });
                widgets::labeled_slider(ui, "Scale", &mut b.scale, 0.1..=6.0, 2, "×");
                widgets::labeled_slider(ui, "Spacing", &mut b.spacing, 0.02..=3.0, 2, "");
                if b.kind == doc::BrushKind::Scatter {
                    widgets::labeled_slider(ui, "Scatter", &mut b.scatter, 0.0..=1.5, 2, "");
                    widgets::labeled_slider(ui, "Jitter", &mut b.angle_jitter, 0.0..=180.0, 0, "°");
                }
                ui.horizontal(|ui| {
                    if ui.button(format!("Apply {name}")).clicked() {
                        app.state.brush = Some(b.clone());
                        app.state.stroke.brush = Some(b.clone());
                        if app.state.stroke.width <= 0.0 {
                            app.state.stroke.width = 6.0;
                        }
                        let n = crate::ops::set_brush(&mut app.host.doc, Some(b));
                        app.touch();
                        app.state
                            .notify(format!("{name} applied to {n} object(s)"), true);
                    }
                });
                ui.separator();
            }
        });
    if !open {
        app.dialog = Dialog::None;
    }
}

fn show_export(app: &mut VectorApp, ctx: &egui::Context) {
    if app.dialog != Dialog::Export {
        return;
    }
    let mut open = true;
    let mut run = false;
    egui::Window::new("Export raster")
        .open(&mut open)
        .collapsible(false)
        .default_width(400.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("File");
                ui.add(egui::TextEdit::singleline(&mut app.export_path).desired_width(240.0));
            });
            ui.horizontal(|ui| {
                if ui.button("Browse…").clicked() {
                    if let Some(p) = solis_ui::project::pick_save(
                        "Export image",
                        &format!("{}.png", crate::ui::default_export_stem(&app.host)),
                        &[
                            ("PNG", &["png"]),
                            ("JPEG", &["jpg", "jpeg"]),
                            ("TIFF", &["tif", "tiff"]),
                            ("WebP", &["webp"]),
                            ("BMP", &["bmp"]),
                        ],
                    ) {
                        app.export_path = p.to_string_lossy().to_string();
                        if let Some(f) = Format::from_path(&p) {
                            app.export_format = f;
                        }
                    }
                }
                egui::ComboBox::from_id_salt("export-format")
                    .selected_text(format!("{:?}", app.export_format))
                    .width(90.0)
                    .show_ui(ui, |ui| {
                        for f in [
                            Format::Png,
                            Format::Jpeg,
                            Format::Tiff,
                            Format::WebP,
                            Format::Bmp,
                        ] {
                            ui.selectable_value(&mut app.export_format, f, format!("{f:?}"));
                        }
                    });
            });
            widgets::labeled_slider(ui, "Scale", &mut app.export_scale, 0.1..=8.0, 2, "×");
            let ab = app.host.doc.artboard().clone();
            let w = (ab.width * app.export_scale).round().max(1.0);
            let h = (ab.height * app.export_scale).round().max(1.0);
            widgets::kv_row(ui, "Pixels", &format!("{w:.0} × {h:.0}"));
            let mut q = app.export_quality as f32;
            if widgets::labeled_slider(ui, "Quality", &mut q, 10.0..=100.0, 0, "") {
                app.export_quality = q.round() as u8;
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Export").clicked() {
                    run = true;
                }
                if ui.button("Cancel").clicked() {
                    app.dialog = Dialog::None;
                }
            });
        });
    let path = PathBuf::from(app.export_path.trim());
    let path = match Format::from_path(&path) {
        Some(_) => path,
        None => {
            // Fix up the extension so the codec has something to write.
            let ext = match app.export_format {
                Format::Png => "png",
                Format::Jpeg => "jpg",
                Format::Tiff => "tif",
                Format::WebP => "webp",
                Format::Bmp => "bmp",
                _ => "png",
            };
            let mut s = path.to_string_lossy().to_string();
            s.push('.');
            s.push_str(ext);
            PathBuf::from(s)
        }
    };
    if run {
        if app.export_path.trim().is_empty() {
            app.state.notify("Choose an output path first", false);
        } else {
            app.run_export_raster(path, app.export_quality, app.export_scale);
        }
    } else if !open {
        app.dialog = Dialog::None;
    }
}

fn show_export_svg(app: &mut VectorApp, ctx: &egui::Context) {
    if app.dialog != Dialog::ExportSvg {
        return;
    }
    let mut open = true;
    let mut run = false;
    egui::Window::new("Export SVG")
        .open(&mut open)
        .collapsible(false)
        .default_width(400.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("File");
                ui.add(egui::TextEdit::singleline(&mut app.export_path).desired_width(240.0));
            });
            if ui.button("Browse…").clicked() {
                if let Some(p) = solis_ui::project::pick_save(
                    "Export SVG",
                    &format!("{}.svg", crate::ui::default_export_stem(&app.host)),
                    &[("SVG", &["svg"])],
                ) {
                    app.export_path = p.to_string_lossy().to_string();
                }
            }
            ui.checkbox(
                &mut app.prefs.show_artboard_bg,
                "Include artboard background",
            );
            ui.label(
                RichText::new(
                    "Gradients become <linearGradient>/<radialGradient> definitions, \
                     strokes keep their cap, join and dash settings.",
                )
                .weak()
                .size(11.0),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Export").clicked() {
                    run = true;
                }
                if ui.button("Cancel").clicked() {
                    app.dialog = Dialog::None;
                }
            });
        });
    if run {
        let mut p = PathBuf::from(app.export_path.trim());
        if p.extension().is_none() {
            p.set_extension("svg");
        }
        app.run_export_svg(p);
    } else if !open {
        app.dialog = Dialog::None;
    }
}

fn show_export_pdf(app: &mut VectorApp, ctx: &egui::Context) {
    if app.dialog != Dialog::ExportPdf {
        return;
    }
    let mut open = true;
    let mut run = false;
    egui::Window::new("Export PDF")
        .open(&mut open)
        .collapsible(false)
        .default_width(400.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("File");
                ui.add(egui::TextEdit::singleline(&mut app.export_path).desired_width(240.0));
            });
            if ui.button("Browse…").clicked() {
                if let Some(p) = solis_ui::project::pick_save(
                    "Export PDF",
                    &format!("{}.pdf", crate::ui::default_export_stem(&app.host)),
                    &[("PDF", &["pdf"])],
                ) {
                    app.export_path = p.to_string_lossy().to_string();
                }
            }
            ui.label(
                RichText::new(
                    "Paths stay vector (cubic Béziers are preserved). Gradients are \
                     flattened to their average solid colour.",
                )
                .weak()
                .size(11.0),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Export").clicked() {
                    run = true;
                }
                if ui.button("Cancel").clicked() {
                    app.dialog = Dialog::None;
                }
            });
        });
    if run {
        let mut p = PathBuf::from(app.export_path.trim());
        if p.extension().is_none() {
            p.set_extension("pdf");
        }
        app.run_export_pdf(p);
    } else if !open {
        app.dialog = Dialog::None;
    }
}

fn show_prefs(app: &mut VectorApp, ctx: &egui::Context) {
    if app.dialog != Dialog::Preferences {
        return;
    }
    let mut open = true;
    egui::Window::new("Preferences")
        .open(&mut open)
        .default_width(380.0)
        .show(ctx, |ui| {
            widgets::section(ui, "Editing");
            widgets::labeled_slider(
                ui,
                "Snap distance",
                &mut app.prefs.snap_px,
                0.0..=40.0,
                1,
                " px",
            );
            ui.checkbox(
                &mut app.prefs.snap_guides,
                "Snap to guides and artboard edges",
            );
            ui.checkbox(&mut app.prefs.show_guides, "Show guides");
            ui.checkbox(&mut app.prefs.rulers, "Show rulers");
            ui.checkbox(&mut app.prefs.show_artboard_bg, "Show artboard background");

            widgets::section(ui, "Tool defaults");
            ui.horizontal(|ui| {
                ui.label("Polygon sides");
                let mut v = app.prefs.polygon_sides as f32;
                if ui
                    .add(egui::DragValue::new(&mut v).range(3.0..=64.0))
                    .changed()
                {
                    app.prefs.polygon_sides = v.round() as u32;
                }
            });
            ui.horizontal(|ui| {
                ui.label("Star points");
                let mut v = app.prefs.star_points as f32;
                if ui
                    .add(egui::DragValue::new(&mut v).range(3.0..=64.0))
                    .changed()
                {
                    app.prefs.star_points = v.round() as u32;
                }
            });
            widgets::labeled_slider(
                ui,
                "Star inner",
                &mut app.prefs.star_inner,
                0.05..=0.95,
                2,
                "",
            );
            widgets::labeled_slider(
                ui,
                "Corner radius",
                &mut app.prefs.rect_corner,
                0.0..=200.0,
                1,
                " u",
            );
            widgets::labeled_slider(
                ui,
                "Spiral turns",
                &mut app.prefs.spiral_turns,
                0.5..=20.0,
                1,
                "",
            );

            widgets::section(ui, "Export defaults");
            widgets::labeled_slider(ui, "Scale", &mut app.prefs.export_scale, 0.1..=8.0, 2, "×");
            let mut q = app.prefs.export_quality as f32;
            if widgets::labeled_slider(ui, "Quality", &mut q, 10.0..=100.0, 0, "") {
                app.prefs.export_quality = q.round() as u8;
            }

            widgets::section(ui, "Autosave");
            ui.horizontal(|ui| {
                ui.label("Interval");
                let mut m = app.prefs.autosave_minutes as f32;
                if ui
                    .add(
                        egui::DragValue::new(&mut m)
                            .range(0.0..=60.0)
                            .suffix(" min"),
                    )
                    .changed()
                {
                    app.prefs.autosave_minutes = m.round() as u32;
                    app.host.autosave_interval_ms = app.prefs.autosave_minutes as u64 * 60_000;
                }
            });
            ui.label(RichText::new("0 disables autosave.").weak().size(11.0));

            ui.separator();
            if ui.button("Save preferences").clicked() {
                app.prefs.write_into(&mut app.host.settings);
                let p = app.host.settings_path.clone();
                if let Some(dir) = p.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                match serde_json::to_string_pretty(&app.host.settings) {
                    Ok(s) => match std::fs::write(&p, s) {
                        Ok(()) => app.state.notify(format!("Saved {}", p.display()), true),
                        Err(e) => app
                            .state
                            .notify(format!("Could not write settings: {e}"), false),
                    },
                    Err(e) => app.state.notify(format!("Serialise failed: {e}"), false),
                }
            }
        });
    if !open {
        app.dialog = Dialog::None;
    }
}

fn show_limitations(app: &mut VectorApp, ctx: &egui::Context) {
    if !app.show_limitations {
        return;
    }
    let mut open = app.show_limitations;
    egui::Window::new("Known limitations")
        .open(&mut open)
        .default_width(520.0)
        .default_height(420.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(
                    "Solis Vector is an alpha build. These features are genuinely not \
                     implemented — they are listed here rather than faked in the UI.",
                )
                .weak(),
            );
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (feature, detail) in LIMITATIONS {
                    ui.label(RichText::new(feature).strong());
                    ui.label(RichText::new(detail).size(12.0));
                    ui.add_space(6.0);
                }
            });
        });
    app.show_limitations = open;
}

/// Seed a document with a demo composition (used by Extras > Load Sample).
pub fn sample_document() -> doc::Document {
    let mut d = doc::Document::new(900.0, 600.0);
    d.artboards[0].background = Rgba8::new(252, 251, 248, 255);

    let mut bg = VectorObject::new(0, "Backdrop", Path::rect(Rect::new(0.0, 0.0, 900.0, 600.0)));
    bg.style = doc::FillStroke::filled(Rgba8::new(246, 243, 236, 255));
    d.insert(bg, true);

    // Horizon band with a linear gradient (sky).
    let mut sky = VectorObject::new(0, "Sky", Path::rect(Rect::new(0.0, 0.0, 900.0, 380.0)));
    sky.style.fill = PaintStyle::Linear {
        from: Point::new(0.0, 0.0),
        to: Point::new(0.0, 380.0),
        stops: vec![
            (0.0, Rgba8::new(56, 96, 170, 255)),
            (0.65, Rgba8::new(176, 202, 230, 255)),
            (1.0, Rgba8::new(250, 214, 168, 255)),
        ],
    };
    sky.style.fill_disabled = false;
    d.insert(sky, true);

    // Sun with a radial gradient.
    let mut sun = VectorObject::new(
        0,
        "Sun",
        Path::ellipse(Point::new(700.0, 150.0), 62.0, 62.0),
    );
    sun.style.fill = PaintStyle::Radial {
        center: Point::new(700.0, 150.0),
        radius: 62.0,
        stops: vec![
            (0.0, Rgba8::new(255, 246, 210, 255)),
            (1.0, Rgba8::new(255, 176, 72, 255)),
        ],
    };
    sun.style.fill_disabled = false;
    d.insert(sun, true);

    // Two hills built from live shapes so they stay editable.
    let mut hill_l = VectorObject::new(0, "Hill left", Path::new());
    hill_l.live = Some(doc::LiveShape::Ellipse {
        cx: 250.0,
        cy: 560.0,
        rx: 340.0,
        ry: 210.0,
    });
    hill_l.path = hill_l.live.as_ref().unwrap().to_path();
    hill_l.style = doc::FillStroke::filled(Rgba8::new(58, 110, 88, 255));
    d.insert(hill_l, true);

    let mut hill_r = VectorObject::new(0, "Hill right", Path::new());
    hill_r.live = Some(doc::LiveShape::Ellipse {
        cx: 660.0,
        cy: 600.0,
        rx: 300.0,
        ry: 180.0,
    });
    hill_r.path = hill_r.live.as_ref().unwrap().to_path();
    hill_r.style = doc::FillStroke::filled(Rgba8::new(36, 84, 66, 255));
    d.insert(hill_r, true);

    // A brush stroke crossing the sky (ribbon brush).
    let mut stroke_path = Path::new();
    let mut sp = solis_geom::SubPath::start(Point::new(60.0, 300.0));
    sp.cubic_to(
        Point::new(220.0, 200.0),
        Point::new(420.0, 380.0),
        Point::new(620.0, 260.0),
    );
    stroke_path.subpaths.push(sp);
    let mut brush = VectorObject::new(0, "Brush stroke", stroke_path);
    brush.style = doc::FillStroke::stroked(Rgba8::new(255, 255, 255, 255), 10.0);
    brush.style.stroke.brush = BrushStyle::builtin("Ink brush");
    d.insert(brush, true);

    // Typography, baked to outlines.
    let style = solis_text::TextStyle {
        family: "Arial".into(),
        size: 64.0,
        bold: true,
        color: Rgba8::new(28, 36, 52, 255),
        ..Default::default()
    };
    let mut title = VectorObject::new(0, "Title", Path::new());
    title.text = Some(doc::TextObject {
        content: "Solis Vector".into(),
        style: style.clone(),
        max_width: 0.0,
        on_path: None,
        start_offset: 0.0,
    });
    title.transform = solis_geom::Affine::translate(64.0, 60.0);
    // Outlines are baked by the app when fonts are available; until then the
    // object still carries its text payload so it renders live.
    title.style = doc::FillStroke::filled(style.color);
    d.insert(title, true);

    d.active_object = 3;
    d.selection = vec![d.objects[3].id];
    d
}

/// Presets for the New Document dialog, exposed for tests.
pub fn preset_count() -> usize {
    PRESETS.len()
}

/// Empty document used when the app starts with nothing recovered.
pub fn blank_document() -> doc::Document {
    let mut d = doc::Document::new(800.0, 600.0);
    d.artboards[0].background = Rgba8::WHITE;
    d
}

/// Artboard helper used by tests and the setup dialog.
pub fn resize_artboard(d: &mut doc::Document, w: f32, h: f32) {
    d.width = w.max(1.0);
    d.height = h.max(1.0);
    let i = d.active_artboard.min(d.artboards.len().saturating_sub(1));
    if let Some(ab) = d.artboards.get_mut(i) {
        ab.width = d.width;
        ab.height = d.height;
    }
}

fn _unused(_: &Artboard, _: &StrokePaint, _: Tool, _: Prefs, _: &Ui) {}
