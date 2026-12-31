//! The visible panels: top toolbar, left filmstrip / library grid, right inspector +
//! develop controls, and the centre canvas with its crop bar.
//!
//! Panels only *read* state and call the command methods in [`crate::app`]; no model
//! logic lives here. Geometry helpers are pure so they can be tested headlessly.

use crate::app::{Dialog, Module, ViewMode};
use crate::canvas_view::{aspect_preset, show_canvas};
use crate::catalog::{ColorLabel, Filter, Flag, SortOrder};
use crate::develop::{Crop, DevelopSettings, CROP_ASPECTS, HSL_NAMES};
use crate::export::ExportFormat;
use crate::library::format_bytes;
use crate::presets::Preset;
use crate::preview::ProofKind;
use crate::ui::{Chrome, DarkroomApp};
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use solis_ui::widgets::{kv_row, labeled_slider};

/// Develop panel sections, in display order.
pub const SECTIONS: [&str; 7] = [
    "Light",
    "Tone curve",
    "Colour",
    "Detail",
    "Effects",
    "Geometry",
    "Presets",
];

// --------------------------------------------------------------------------- maths

/// Card metrics for the library grid: `(columns, card_width, card_height)`.
///
/// `avail_w` is the usable panel width and `columns` the requested column count. The
/// column count is reduced when cards would fall below 96 px so the grid never
/// produces unusable slivers.
pub fn grid_metrics(avail_w: f32, columns: usize) -> (usize, f32, f32) {
    let spacing = 6.0;
    let mut cols = columns.clamp(1, 12);
    let usable = (avail_w - spacing * (cols as f32 - 1.0)).max(1.0);
    let mut card_w = usable / cols as f32;
    while card_w < 96.0 && cols > 1 {
        cols -= 1;
        card_w = (avail_w - spacing * (cols as f32 - 1.0)).max(1.0) / cols as f32;
    }
    let card_w = card_w.max(32.0);
    let card_h = (card_w * 0.72 + 26.0).max(56.0);
    (cols, card_w, card_h)
}

/// Letterbox `src_aspect` (w/h) inside `area`, centred.
pub fn letterbox(area: Rect, src_aspect: f32) -> Rect {
    if !src_aspect.is_finite() || src_aspect <= 0.0 || area.width() <= 0.0 || area.height() <= 0.0 {
        return area;
    }
    let area_aspect = area.width() / area.height().max(1e-3);
    if area_aspect > src_aspect {
        let w = area.height() * src_aspect;
        Rect::from_center_size(area.center(), Vec2::new(w, area.height()))
    } else {
        let h = area.width() / src_aspect;
        Rect::from_center_size(area.center(), Vec2::new(area.width(), h))
    }
}

/// Label text for the flag/label filter chips.
pub fn flag_filter_text(f: Option<Flag>) -> &'static str {
    match f {
        None => "Any flag",
        Some(Flag::None) => "Unflagged",
        Some(Flag::Pick) => "Picks",
        Some(Flag::Reject) => "Rejects",
    }
}

fn draw_stars(painter: &egui::Painter, right_bottom: Pos2, rating: u8, max: u8) {
    let r = 3.0;
    let gap = 8.0;
    for i in 0..max {
        let filled = i < rating;
        let center = Pos2::new(right_bottom.x - (max - 1 - i) as f32 * gap, right_bottom.y);
        if filled {
            painter.circle_filled(center, r, Chrome::STAR);
        } else {
            painter.circle_stroke(center, r, Stroke::new(1.0, Color32::from_white_alpha(70)));
        }
    }
}

// ------------------------------------------------------------------------- toolbar

pub fn toolbar(app: &mut DarkroomApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        // Module switch.
        if ui
            .toggle_value(&mut (app.state.module == Module::Library), "Library")
            .clicked()
        {
            app.state.module = Module::Library;
            app.state.grid_mode = true;
        }
        if ui
            .toggle_value(&mut (app.state.module == Module::Develop), "Develop")
            .clicked()
        {
            app.state.module = Module::Develop;
            app.state.grid_mode = false;
        }

        ui.separator();

        // Before / after.
        let mut ba = app.state.view_mode != ViewMode::After;
        if ui
            .toggle_value(&mut ba, "Before/After")
            .on_hover_text("Compare the developed proof with the original (\\ )")
            .clicked()
        {
            app.state.view_mode = app.state.view_mode.toggle_before_after();
        }
        let mut split = app.state.view_mode == ViewMode::Split;
        if ui
            .toggle_value(&mut split, "Split")
            .on_hover_text("Original on the left, developed on the right")
            .clicked()
        {
            app.state.view_mode = if split {
                ViewMode::Split
            } else {
                ViewMode::After
            };
        }

        // Crop.
        let mut cropping = app.canvas.cropping;
        if ui
            .toggle_value(&mut cropping, "Crop")
            .on_hover_text("Crop & straighten overlay (C)")
            .clicked()
        {
            app.canvas.cropping = cropping;
            if cropping {
                app.canvas.request_fit();
            }
        }

        ui.separator();

        // Zoom.
        if ui
            .small_button("Fit")
            .on_hover_text("Fit to window (Ctrl+0)")
            .clicked()
        {
            app.canvas.request_fit();
        }
        if ui
            .small_button("100%")
            .on_hover_text("Actual size (Ctrl+1)")
            .clicked()
        {
            app.canvas.zoom = 1.0;
            app.canvas.pan = Vec2::ZERO;
        }
        if ui
            .small_button("−")
            .on_hover_text("Zoom out (Ctrl+-)")
            .clicked()
        {
            app.canvas.zoom = (app.canvas.zoom / 1.25).max(0.02);
        }
        if ui
            .small_button("+")
            .on_hover_text("Zoom in (Ctrl++)")
            .clicked()
        {
            app.canvas.zoom = (app.canvas.zoom * 1.25).min(32.0);
        }
        ui.label(
            RichText::new(format!("{:.0}%", app.canvas.zoom * 100.0))
                .monospace()
                .weak()
                .size(11.0),
        );

        // Right-aligned: search + sort.
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut sort = app.state.prefs.sort;
            egui::ComboBox::from_id_salt("toolbar-sort")
                .width(124.0)
                .selected_text(sort.name())
                .show_ui(ui, |ui| {
                    for s in [
                        SortOrder::ImportOrder,
                        SortOrder::Name,
                        SortOrder::Rating,
                        SortOrder::CaptureDate,
                    ] {
                        ui.selectable_value(&mut sort, s, s.name());
                    }
                });
            if sort != app.state.prefs.sort {
                app.state.sort_by(sort);
            }

            let mut text = app.state.filter.text.clone();
            let resp = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .hint_text("Search name, keyword, camera…")
                    .desired_width(200.0),
            );
            if resp.changed() {
                app.state.filter.text = text;
                app.state.refresh_visible();
            }
            ui.label(RichText::new("Filter").weak().size(11.0));
        });
    });
}

// ------------------------------------------------------------------------ filmstrip

pub fn filmstrip(app: &mut DarkroomApp, ui: &mut Ui, ctx: &egui::Context) {
    filter_strip(app, ui);
    ui.separator();

    if app.state.visible.is_empty() {
        ui.add_space(12.0);
        if app.state.catalog.is_empty() {
            ui.label(RichText::new("The catalog is empty.").strong());
            ui.label("Import a folder from Catalog > Import folder… (Ctrl+I), or drop files onto this window.");
        } else {
            ui.label(RichText::new("No photo matches the filter.").strong());
            if ui.button("Clear filter").clicked() {
                app.state.filter = Filter::default();
                app.state.refresh_visible();
            }
        }
        return;
    }

    let cols = if app.state.module == Module::Library {
        app.state.prefs.grid_columns
    } else {
        1
    };
    let avail = ui.available_width();
    let (cols, card_w, card_h) = grid_metrics(avail, cols);
    let ids = app.state.visible.clone();

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("dr-filmstrip-scroll")
        .show(ui, |ui| {
            for row in ids.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for &id in row {
                        photo_card(app, ui, ctx, id, Vec2::new(card_w, card_h));
                    }
                });
                ui.add_space(6.0);
            }
        });
}

/// Compact rating / label / flag filter row.
fn filter_strip(app: &mut DarkroomApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Rating").weak().size(11.0));
        let mut min = app.state.filter.min_rating;
        egui::ComboBox::from_id_salt("filter-rating")
            .width(52.0)
            .selected_text(if min == 0 {
                "Any".to_string()
            } else {
                format!("{min}+")
            })
            .show_ui(ui, |ui| {
                for v in 0..=5u8 {
                    ui.selectable_value(
                        &mut min,
                        v,
                        if v == 0 {
                            "Any".to_string()
                        } else {
                            format!("{v}+")
                        },
                    );
                }
            });
        if min != app.state.filter.min_rating {
            app.state.filter.min_rating = min;
            app.state.refresh_visible();
        }

        let mut flag = app.state.filter.flag;
        egui::ComboBox::from_id_salt("filter-flag")
            .width(84.0)
            .selected_text(flag_filter_text(flag))
            .show_ui(ui, |ui| {
                for v in [None, Some(Flag::None), Some(Flag::Pick), Some(Flag::Reject)] {
                    ui.selectable_value(&mut flag, v, flag_filter_text(v));
                }
            });
        if flag != app.state.filter.flag {
            app.state.filter.flag = flag;
            app.state.refresh_visible();
        }
    });

    // Colour label chips act as a multi-select filter.
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Label").weak().size(11.0));
        for label in ColorLabel::ALL {
            let (r, g, b) = label.rgb();
            let active = app.state.filter.labels.contains(&label);
            let text = RichText::new(label.name()).size(11.0).color(if active {
                Color32::BLACK
            } else {
                Color32::from_rgb(r, g, b)
            });
            let btn = egui::Button::new(text).small().fill(if active {
                Color32::from_rgb(r, g, b)
            } else {
                Color32::from_rgb(30, 33, 39)
            });
            if ui.add(btn).clicked() {
                if active {
                    app.state.filter.labels.retain(|l| *l != label);
                } else {
                    app.state.filter.labels.push(label);
                }
                app.state.refresh_visible();
            }
        }
    });

    ui.horizontal_wrapped(|ui| {
        let mut vc = app.state.filter.virtual_copies == Some(true);
        if ui
            .toggle_value(&mut vc, RichText::new("Virtual copies").size(11.0))
            .clicked()
        {
            app.state.filter.virtual_copies = if vc { Some(true) } else { None };
            app.state.refresh_visible();
        }
        let mut raw = app.state.filter.raw_only == Some(true);
        if ui
            .toggle_value(&mut raw, RichText::new("RAW only").size(11.0))
            .clicked()
        {
            app.state.filter.raw_only = if raw { Some(true) } else { None };
            app.state.refresh_visible();
        }
        let mut missing = app.state.filter.missing_only;
        if ui
            .toggle_value(&mut missing, RichText::new("Missing files").size(11.0))
            .clicked()
        {
            app.state.filter.missing_only = missing;
            app.state.refresh_visible();
        }
        if !app.state.filter.is_empty() && ui.small_button("Clear all filters").clicked() {
            app.state.filter = Filter::default();
            app.state.refresh_visible();
        }
    });
}

/// One photo card. Selection semantics follow Lightroom: click = select only,
/// Ctrl+click = toggle, Shift+click = range from the anchor.
fn photo_card(app: &mut DarkroomApp, ui: &mut Ui, ctx: &egui::Context, id: u64, size: Vec2) {
    let Some(photo) = app.state.catalog.get(id) else {
        return;
    };
    let name = photo.name.clone();
    let rating = photo.rating;
    let label_rgb = photo.label.rgb();
    let has_label = photo.label != ColorLabel::None;
    let missing = photo.missing;
    let is_virtual = photo.virtual_copy;
    let is_current = app.state.current == Some(id);
    let is_selected = app.state.selection.contains(&id);
    let tip = format!("{}\n{}", photo.name, photo.meta.summary());

    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter_at(rect);

    let bg = if is_selected {
        Color32::from_rgb(52, 64, 84)
    } else {
        Chrome::STRIPE
    };
    painter.rect_filled(rect, 4.0, bg);

    // Thumbnail area.
    let inner = Rect::from_min_max(
        rect.min + Vec2::new(4.0, 4.0),
        Pos2::new(rect.max.x - 4.0, rect.max.y - 22.0),
    );
    painter.rect_filled(inner, 2.0, Color32::from_rgb(18, 19, 22));

    let mut drawn = false;
    if let Some(key) = app.state.thumb_key(id) {
        if let Some(tex) = app.textures.thumb_texture(ctx, &app.state.cache, key) {
            if let Some(proof) = app.state.cache.peek(&key) {
                let aspect = proof.surface.width as f32 / proof.surface.height.max(1) as f32;
                let dst = letterbox(inner, aspect);
                painter.image(
                    tex,
                    dst,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                drawn = true;
                if let Some(err) = &proof.error {
                    painter.text(
                        inner.center(),
                        egui::Align2::CENTER_CENTER,
                        "unreadable",
                        egui::FontId::proportional(10.0),
                        Chrome::DANGER,
                    );
                    let _ = err;
                }
            }
        }
    }
    if !drawn {
        painter.text(
            inner.center(),
            egui::Align2::CENTER_CENTER,
            "…",
            egui::FontId::proportional(16.0),
            Chrome::TEXT_WEAK,
        );
    }

    // Colour label swatch.
    if has_label {
        let r = Rect::from_min_size(inner.min + Vec2::new(3.0, 3.0), Vec2::splat(9.0));
        painter.rect_filled(
            r,
            2.0,
            Color32::from_rgb(label_rgb.0, label_rgb.1, label_rgb.2),
        );
    }

    // Footer: name + stars.
    painter.text(
        Pos2::new(rect.left() + 6.0, rect.bottom() - 17.0),
        egui::Align2::LEFT_TOP,
        &name,
        egui::FontId::proportional(10.5),
        if missing {
            Chrome::DANGER
        } else {
            Color32::from_white_alpha(215)
        },
    );
    if is_virtual {
        painter.text(
            Pos2::new(rect.right() - 6.0, rect.top() + 4.0),
            egui::Align2::RIGHT_TOP,
            "VC",
            egui::FontId::proportional(9.0),
            Chrome::ACCENT,
        );
    }
    draw_stars(
        &painter,
        Pos2::new(rect.right() - 30.0, rect.bottom() - 10.0),
        rating,
        5,
    );

    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(
            if is_current { 2.0 } else { 1.0 },
            if is_current {
                Chrome::ACCENT
            } else {
                Color32::from_white_alpha(20)
            },
        ),
        StrokeKind::Inside,
    );

    if missing {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "missing file",
            egui::FontId::proportional(10.0),
            Chrome::DANGER,
        );
    }

    if resp.clicked() {
        let (ctrl, shift) =
            ctx.input(|i| (i.modifiers.command || i.modifiers.ctrl, i.modifiers.shift));
        if shift {
            app.state.extend_select(id);
            app.note_photo_change();
        } else if ctrl {
            app.state.toggle_select(id);
            app.note_photo_change();
        } else {
            app.state.select_only(id);
            app.note_photo_change();
        }
    }
    if resp.double_clicked() {
        app.state.select_only(id);
        app.state.module = Module::Develop;
        app.state.grid_mode = false;
        app.note_photo_change();
    }
    if resp.hovered() {
        resp.on_hover_text(tip);
    }
}

// --------------------------------------------------------------------- right panel

pub fn right_panel(app: &mut DarkroomApp, ui: &mut Ui, ctx: &egui::Context) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt("dr-right-scroll")
        .show(ui, |ui| {
            histogram(app, ui, ctx);
            ui.add_space(4.0);
            match app.state.module {
                Module::Library => library_inspector(app, ui),
                Module::Develop => develop_panel(app, ui),
            }
        });
}

fn histogram(app: &mut DarkroomApp, ui: &mut Ui, ctx: &egui::Context) {
    if !app.state.show_histogram {
        return;
    }
    if app.state.cache.is_empty() {
        ui.label(
            RichText::new("Histogram — the cache is empty")
                .weak()
                .size(11.0),
        );
        return;
    }
    let Some((key, _settings)) = app.canvas_proof_request() else {
        ui.label(RichText::new("No photo selected").weak());
        return;
    };
    let mut ready = false;
    if let Some(proof) = app.state.cache.peek(&key) {
        ready = true;
        let h = app.textures.histogram(key, proof);
        h.ui(ui);
        ui.horizontal(|ui| {
            ui.checkbox(&mut h.show_r, RichText::new("R").size(10.0));
            ui.checkbox(&mut h.show_g, RichText::new("G").size(10.0));
            ui.checkbox(&mut h.show_b, RichText::new("B").size(10.0));
            ui.checkbox(&mut h.show_lum, RichText::new("Lum").size(10.0));
        });
    }
    if !ready {
        ui.label(
            RichText::new("Histogram — waiting for proof…")
                .weak()
                .size(11.0),
        );
    }
    let _ = ctx;
}

fn library_inspector(app: &mut DarkroomApp, ui: &mut Ui) {
    let Some(id) = app.state.current else {
        ui.label("Select a photo to inspect it.");
        return;
    };
    let Some(photo) = app.state.catalog.get(id) else {
        return;
    };
    let name = photo.name.clone();
    let path = photo.path.clone();
    let missing = photo.missing;
    let bytes = photo.file_bytes;
    let meta = photo.meta.clone();
    let keywords = photo.keywords.clone();
    let rating = photo.rating;
    let label = photo.label;
    let flag = photo.flag;
    let virtual_copy = photo.virtual_copy;
    let is_raw = meta.is_raw;
    let mut developed_dims = None;
    let mut from_raw = false;
    if let Some(key) = app.state.canvas_key(ProofKind::Standard) {
        if let Some(p) = app.state.cache.peek(&key) {
            developed_dims = Some((p.original_size, (p.surface.width, p.surface.height)));
            from_raw = p.from_raw;
        }
    }

    ui.add_space(6.0);
    ui.label(RichText::new(&name).strong());
    ui.label(
        RichText::new(path.display().to_string())
            .weak()
            .size(10.0)
            .monospace(),
    );
    if missing {
        ui.horizontal(|ui| {
            let tint = Chrome::DANGER;
            ui.add(
                egui::Image::new((
                    solis_ui::icons::Icon::CLOSE.texture(ui.ctx()),
                    egui::vec2(11.0, 11.0),
                ))
                .tint(tint),
            );
            ui.label(
                RichText::new("file not found on disk")
                    .color(tint)
                    .size(11.0),
            );
        });
    }
    ui.separator();

    kv_row(ui, "Format", if is_raw { "Camera RAW" } else { "Raster" });
    if is_raw && from_raw {
        kv_row(ui, "RAW path", "bilinear demosaic");
    }
    if let Some((orig, proof)) = developed_dims {
        kv_row(ui, "Original", &format!("{} × {}", orig.0, orig.1));
        kv_row(ui, "Proof", &format!("{} × {}", proof.0, proof.1));
    } else if meta.width > 0 {
        kv_row(
            ui,
            "Dimensions",
            &format!("{} × {}", meta.width, meta.height),
        );
    }
    if bytes > 0 {
        kv_row(ui, "File size", &format_bytes(bytes));
    }
    if let Some(iso) = meta.iso {
        kv_row(ui, "ISO", &iso.to_string());
    }
    for (k, v) in [
        ("Camera", meta.camera.clone()),
        ("Lens", meta.lens.clone()),
        ("Shutter", meta.exposure_time.clone()),
        ("Aperture", meta.f_number.clone()),
        ("Focal length", meta.focal_length.clone()),
        ("Captured", meta.date_time.clone()),
    ] {
        if let Some(v) = v {
            if !v.trim().is_empty() {
                kv_row(ui, k, &v);
            }
        }
    }
    if virtual_copy {
        kv_row(ui, "Kind", "Virtual copy");
    }

    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Rating").weak().size(12.0));
        for i in 1..=5u8 {
            let filled = i <= rating;
            // Icon buttons, not ●/○: the proportional font has neither glyph.
            let icon = if filled {
                solis_ui::icons::Icon::STAR_FILLED
            } else {
                solis_ui::icons::Icon::STAR
            };
            let tint = if filled {
                Chrome::STAR
            } else {
                ui.visuals().weak_text_color()
            };
            let btn = egui::Button::image(
                egui::Image::new((icon.texture(ui.ctx()), egui::vec2(15.0, 15.0))).tint(tint),
            )
            .frame(false);
            if ui.add(btn).on_hover_text(format!("{i} star(s)")).clicked() {
                app.state.set_rating(i as i32);
            }
        }
        if ui.small_button("0").on_hover_text("Clear rating").clicked() {
            app.state.set_rating(0);
        }
    });

    ui.horizontal(|ui| {
        ui.label(RichText::new("Flag").weak().size(12.0));
        let mut p = flag == Flag::Pick;
        if ui.toggle_value(&mut p, "Pick").clicked() {
            app.state.set_flag(if p { Flag::Pick } else { Flag::None });
        }
        let mut r = flag == Flag::Reject;
        if ui.toggle_value(&mut r, "Reject").clicked() {
            app.state
                .set_flag(if r { Flag::Reject } else { Flag::None });
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Label").weak().size(12.0));
        for l in ColorLabel::ALL {
            let (r, g, b) = l.rgb();
            let text = RichText::new(if l == ColorLabel::None {
                "None"
            } else {
                l.name()
            })
            .size(11.0)
            .color(if label == l {
                Color32::BLACK
            } else {
                Color32::from_rgb(r, g, b)
            });
            let btn = egui::Button::new(text).small().fill(if label == l {
                Color32::from_rgb(r, g, b)
            } else {
                Color32::from_rgb(30, 33, 39)
            });
            if ui.add(btn).clicked() {
                app.state.set_label(l);
            }
        }
    });

    ui.separator();
    ui.label(RichText::new("Keywords").strong().size(12.0));
    if keywords.is_empty() {
        ui.label(RichText::new("none").weak().size(11.0));
    } else {
        ui.horizontal_wrapped(|ui| {
            for kw in &keywords {
                if ui
                    .small_button(format!("{kw}  ×"))
                    .on_hover_text("Remove keyword")
                    .clicked()
                {
                    app.state.remove_keyword(kw);
                }
            }
        });
    }
    ui.horizontal(|ui| {
        let resp = ui.add(
            egui::TextEdit::singleline(&mut app.keyword_input)
                .hint_text("Add keyword…")
                .desired_width(150.0),
        );
        let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (ui.small_button("Add").clicked() || submit) && !app.keyword_input.trim().is_empty() {
            let kw = app.keyword_input.clone();
            if app.state.add_keyword(&kw) {
                app.keyword_input.clear();
            }
        }
    });
    // Existing keywords elsewhere in the catalog, as one-click suggestions.
    let typed = app.keyword_input.trim().to_lowercase();
    let existing: Vec<String> = app
        .state
        .catalog
        .all_keywords()
        .into_iter()
        .filter(|k| !keywords.iter().any(|have| have.eq_ignore_ascii_case(k)))
        .filter(|k| typed.is_empty() || k.to_lowercase().contains(&typed))
        .take(12)
        .collect();
    if !existing.is_empty() {
        ui.label(
            RichText::new("Used elsewhere in the catalog")
                .weak()
                .size(10.0),
        );
        ui.horizontal_wrapped(|ui| {
            for kw in existing {
                if ui
                    .small_button(format!("+ {kw}"))
                    .on_hover_text("Add this keyword")
                    .clicked()
                {
                    app.state.add_keyword(&kw);
                }
            }
        });
    }
}

fn develop_panel(app: &mut DarkroomApp, ui: &mut Ui) {
    if app.state.current.is_none() {
        ui.add_space(8.0);
        ui.label("Select a photo to develop it.");
        return;
    }
    // Crop aspect memory is per photo: switching photos returns the picker to "Free".
    if app.state.crop_aspect_photo != app.state.current {
        app.state.crop_aspect_photo = app.state.current;
        app.state.crop_aspect = 0;
    }

    // Work on a local copy so the whole panel can borrow `d` freely.
    let mut d = app.state.current_settings().unwrap_or_default();
    let before = d.clone();
    let mut dirty = false;
    let mut action: Option<Action> = None;

    ui.horizontal(|ui| {
        if ui
            .small_button("Reset")
            .on_hover_text("Reset all develop settings")
            .clicked()
        {
            action = Some(Action::Reset);
        }
        if ui
            .small_button("Copy")
            .on_hover_text("Copy settings (Ctrl+Shift+C)")
            .clicked()
        {
            action = Some(Action::Copy);
        }
        if ui
            .small_button("Paste")
            .on_hover_text("Paste settings (Ctrl+Shift+V)")
            .clicked()
        {
            action = Some(Action::Paste);
        }
        if ui
            .small_button("Sync")
            .on_hover_text("Sync settings to the selection")
            .clicked()
        {
            action = Some(Action::Sync);
        }
    });

    ui.horizontal(|ui| {
        let chip = develop_chip_text(&d);
        let color = if d.is_identity() {
            Chrome::TEXT_WEAK
        } else {
            Chrome::ACCENT
        };
        ui.label(RichText::new(chip).size(10.5).color(color));
        if let Some(p) = app.state.current_photo() {
            ui.label(RichText::new(format!("· {}", p.name)).weak().size(10.5));
        }
    });

    egui::CollapsingHeader::new(SECTIONS[0])
        .default_open(true)
        .show(ui, |ui| {
            dirty |= labeled_slider(ui, "Exposure", &mut d.exposure, -5.0..=5.0, 2, " EV");
            dirty |= labeled_slider(ui, "Contrast", &mut d.contrast, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Highlights", &mut d.highlights, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Shadows", &mut d.shadows, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Whites", &mut d.whites, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Blacks", &mut d.blacks, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Temperature", &mut d.temperature, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Tint", &mut d.tint, -100.0..=100.0, 0, "");
            ui.separator();
            dirty |= labeled_slider(ui, "Vibrance", &mut d.vibrance, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Saturation", &mut d.saturation, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Clarity", &mut d.clarity, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Dehaze", &mut d.dehaze, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Hue", &mut d.hue, -180.0..=180.0, 0, "°");
        });

    egui::CollapsingHeader::new(SECTIONS[1])
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Drag points; double-click to add or remove. Endpoints are fixed in x.",
                )
                .weak()
                .size(10.0),
            );
            if app.curve_photo != app.state.current {
                app.curve.points = d.tone_curve.iter().map(|p| Pos2::new(p[0], p[1])).collect();
                if app.curve.points.len() < 2 {
                    app.curve.points = vec![Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)];
                }
                app.curve_photo = app.state.current;
            }
            if app.curve.ui(ui, 150.0) {
                let mut pts: Vec<[f32; 2]> = app.curve.points.iter().map(|p| [p.x, p.y]).collect();
                pts.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap_or(std::cmp::Ordering::Equal));
                d.tone_curve = pts;
                dirty = true;
            }
            if ui.small_button("Reset curve").clicked() {
                app.curve.reset();
                d.tone_curve = vec![[0.0, 0.0], [1.0, 1.0]];
                dirty = true;
            }
        });

    egui::CollapsingHeader::new(SECTIONS[2])
        .default_open(false)
        .show(ui, |ui| {
            ui.label(RichText::new("Split toning").strong().size(12.0));
            dirty |= labeled_slider(
                ui,
                "Shadow hue",
                &mut d.split_toning.shadow_hue,
                0.0..=360.0,
                0,
                "°",
            );
            dirty |= labeled_slider(
                ui,
                "Shadow sat",
                &mut d.split_toning.shadow_saturation,
                0.0..=100.0,
                0,
                "",
            );
            dirty |= labeled_slider(
                ui,
                "Highlight hue",
                &mut d.split_toning.highlight_hue,
                0.0..=360.0,
                0,
                "°",
            );
            dirty |= labeled_slider(
                ui,
                "Highlight sat",
                &mut d.split_toning.highlight_saturation,
                0.0..=100.0,
                0,
                "",
            );
            dirty |= labeled_slider(
                ui,
                "Balance",
                &mut d.split_toning.balance,
                -100.0..=100.0,
                0,
                "",
            );

            ui.separator();
            ui.label(RichText::new("HSL / Colour").strong().size(12.0));
            ui.horizontal_wrapped(|ui| {
                for (i, name) in HSL_NAMES.iter().enumerate() {
                    let active = app.hsl_channel == i;
                    if ui
                        .selectable_label(active, RichText::new(*name).size(11.0))
                        .clicked()
                    {
                        app.hsl_channel = i;
                    }
                }
            });
            let idx = app.hsl_channel.min(7);
            let band = &mut d.hsl.bands_mut()[idx];
            dirty |= labeled_slider(ui, "Hue", &mut band.hue, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(
                ui,
                "Saturation",
                &mut band.saturation,
                -100.0..=100.0,
                0,
                "",
            );
            dirty |= labeled_slider(ui, "Luminance", &mut band.luminance, -100.0..=100.0, 0, "");
            if ui.small_button("Reset all HSL").clicked() {
                d.hsl = Default::default();
                dirty = true;
            }
        });

    egui::CollapsingHeader::new(SECTIONS[3])
        .default_open(false)
        .show(ui, |ui| {
            ui.label(RichText::new("Sharpening").strong().size(12.0));
            dirty |= labeled_slider(ui, "Amount", &mut d.sharpening.amount, 0.0..=150.0, 0, "");
            dirty |= labeled_slider(ui, "Radius", &mut d.sharpening.radius, 0.5..=3.0, 2, " px");
            dirty |= labeled_slider(ui, "Detail", &mut d.sharpening.detail, 0.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Masking", &mut d.sharpening.masking, 0.0..=100.0, 0, "");
            ui.label(
                RichText::new(
                    "Detail and Masking are stored but not applied by the current engine.",
                )
                .weak()
                .size(10.0),
            );
            ui.separator();
            ui.label(RichText::new("Noise reduction").strong().size(12.0));
            dirty |= labeled_slider(ui, "Luminance", &mut d.noise_reduction, 0.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Detail", &mut d.noise_detail, 0.0..=100.0, 0, "");
            ui.label(
                RichText::new("Median filter based; not a learned denoiser.")
                    .weak()
                    .size(10.0),
            );
        });

    egui::CollapsingHeader::new(SECTIONS[4])
        .default_open(false)
        .show(ui, |ui| {
            dirty |= labeled_slider(ui, "Vignette", &mut d.lens_vignette, -100.0..=100.0, 0, "");
            dirty |= labeled_slider(ui, "Grain", &mut d.grain, 0.0..=100.0, 0, "");
        });

    egui::CollapsingHeader::new(SECTIONS[5])
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Aspect").weak().size(11.0));
                for (i, (name, _)) in CROP_ASPECTS.iter().enumerate() {
                    if ui
                        .selectable_label(
                            app.state.crop_aspect == i,
                            RichText::new(*name).size(11.0),
                        )
                        .clicked()
                    {
                        app.state.crop_aspect = i;
                        if let Some((w, h)) = app.current_image_dims() {
                            if let Some(c) = aspect_preset(i, w, h) {
                                d.crop = c;
                                dirty = true;
                            }
                        }
                    }
                }
            });
            dirty |= labeled_slider(ui, "Straighten", &mut d.straighten, -45.0..=45.0, 1, "°");
            ui.horizontal(|ui| {
                if ui.small_button("Reset crop").clicked() {
                    d.crop = Crop::default();
                    d.straighten = 0.0;
                    dirty = true;
                }
                let label = if app.canvas.cropping {
                    "Done cropping"
                } else {
                    "Crop mode"
                };
                if ui.small_button(label).clicked() {
                    app.canvas.cropping = !app.canvas.cropping;
                    app.canvas.request_fit();
                }
            });
            ui.label(
                RichText::new(format!(
                    "Crop {:.0}% × {:.0}% at ({:.0}%, {:.0}%)",
                    d.crop.w * 100.0,
                    d.crop.h * 100.0,
                    d.crop.x * 100.0,
                    d.crop.y * 100.0
                ))
                .weak()
                .size(10.0),
            );
        });

    egui::CollapsingHeader::new(SECTIONS[6])
        .default_open(false)
        .show(ui, |ui| {
            let presets: Vec<Preset> = app
                .state
                .preset_store
                .as_ref()
                .map(|s| s.all())
                .unwrap_or_else(crate::presets::builtin_presets);
            for p in presets {
                ui.horizontal(|ui| {
                    let label = RichText::new(&p.name).size(12.0);
                    let resp = ui.selectable_label(false, label).on_hover_text(format!(
                        "{}\nClick to apply. Right-click for a partial merge.",
                        p.description
                    ));
                    if resp.clicked() {
                        action = Some(Action::Preset(p.clone()));
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Merge (only non-default fields)").clicked() {
                            action = Some(Action::MergePreset(p.clone()));
                            ui.close();
                        }
                        if !p.builtin && ui.button("Delete this user preset").clicked() {
                            action = Some(Action::DeletePreset(p.name.clone()));
                            ui.close();
                        }
                    });
                    if !p.builtin
                        && ui
                            .small_button("×")
                            .on_hover_text("Delete this user preset")
                            .clicked()
                    {
                        action = Some(Action::DeletePreset(p.name.clone()));
                    }
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.small_button("Save as user preset…").clicked() {
                    app.state.dialog = Dialog::SavePreset;
                }
                if let Some(store) = &app.state.preset_store {
                    if let Some(err) = store.errors.first() {
                        ui.label(RichText::new(err).color(Chrome::DANGER).size(10.0));
                    }
                }
            });
        });

    // Commit the edited blob back to the catalog.
    if dirty && d != before {
        app.state.edit_develop(|s| *s = d);
    } else if dirty {
        // Values changed and changed back within one frame: still re-render.
        app.state.dirty_develop = true;
    }

    match action {
        Some(Action::Reset) => {
            app.state.reset_develop();
            app.curve_photo = None;
        }
        Some(Action::Copy) => {
            app.state.copy_develop();
        }
        Some(Action::Paste) => {
            app.state.paste_develop();
            app.curve_photo = None;
        }
        Some(Action::Sync) => {
            app.state.sync_to_selection();
        }
        Some(Action::Preset(p)) => {
            let cur = app.state.current_settings().unwrap_or_default();
            let merged = crate::presets::apply_preset(&cur, &p);
            app.state.edit_develop(|s| *s = merged);
            app.curve_photo = None;
            app.state.status = format!("Applied preset “{}”", p.name);
        }
        Some(Action::MergePreset(p)) => {
            let cur = app.state.current_settings().unwrap_or_default();
            let merged = crate::presets::merge_preset(&cur, &p);
            app.state.edit_develop(|s| *s = merged);
            app.curve_photo = None;
            app.state.status = format!("Merged preset “{}” into the current settings", p.name);
        }
        Some(Action::DeletePreset(name)) => {
            if let Some(store) = app.state.preset_store.as_mut() {
                match store.delete(&name) {
                    Ok(()) => app.state.status = format!("Deleted preset {name}"),
                    Err(e) => app.state.notice = Some((e, false)),
                }
            }
        }
        None => {}
    }
}

enum Action {
    Reset,
    Copy,
    Paste,
    Sync,
    Preset(Preset),
    MergePreset(Preset),
    DeletePreset(String),
}

// -------------------------------------------------------------------------- centre

pub fn centre(app: &mut DarkroomApp, ui: &mut Ui, ctx: &egui::Context) {
    if app.canvas.cropping {
        crop_bar(app, ui);
    }

    // Resolve the proofs the canvas wants.
    //
    // The displayed proof goes through `ProofCache::get`, which marks it as recently
    // used so a slider drag cannot evict the frame the user is looking at. Everything
    // else (histogram, thumbnails) uses `peek` and must not disturb the LRU order.
    let after = app.canvas_proof_request();
    let mut tex_after = None;
    let mut dims = (0u32, 0u32);
    let mut missing_after = false;
    if let Some((key, _)) = &after {
        if let Some(proof) = app.state.cache.get(key) {
            if app.state.view_mode != ViewMode::Before {
                dims = (proof.surface.width, proof.surface.height);
            }
            tex_after = Some(app.textures.canvas_texture(ctx, *key, proof));
        } else {
            missing_after = true;
        }
    }

    let mut tex_before = None;
    if matches!(app.state.view_mode, ViewMode::Before | ViewMode::Split) && !app.canvas.cropping {
        if let Some(key) = app.state.canvas_key(ProofKind::Original) {
            if let Some(proof) = app.state.cache.get(&key) {
                if app.state.view_mode == ViewMode::Before {
                    dims = (proof.surface.width, proof.surface.height);
                }
                tex_before = Some(app.textures.before_texture(ctx, key, proof));
            }
        }
    }

    if dims.0 == 0 || dims.1 == 0 {
        // Nothing to show: draw the empty state.
        let (rect, _resp) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, Chrome::CANVAS_BG);
        let msg = if app.state.catalog.is_empty() {
            "No photos yet.\n\nCatalog > Import folder… (Ctrl+I), or drop a folder onto the window."
                .to_string()
        } else if missing_after && app.state.current.is_some() {
            let (w, h) = app.current_image_dims().unwrap_or((0, 0));
            format!(
                "Building the proof of this photo…\n{} × {} px, downscaled to ≤ {} px for the canvas.\n\
                 The work happens on a background thread, so the window stays responsive.",
                w,
                h,
                app.state.prefs.preview.long_edge
            )
        } else {
            "Select a photo in the filmstrip.\nThe proof is built on a background thread."
                .to_string()
        };
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            msg,
            egui::FontId::proportional(13.0),
            Chrome::TEXT_WEAK,
        );
        return;
    }

    let crop = app
        .state
        .current_settings()
        .map(|s| s.crop)
        .unwrap_or_default();
    let view = app.state.view_mode;
    let loading = tex_after.is_none() && tex_before.is_none();
    let (resp, out) = show_canvas(
        ui,
        &mut app.canvas,
        tex_before,
        tex_after,
        dims.0,
        dims.1,
        view,
        crop,
        loading,
        Chrome::CANVAS_BG,
    );

    if let Some(c) = out.crop_changed {
        app.state.edit_develop(|s| s.crop = c);
    }

    // Hover readout in the bottom-left corner of the canvas.
    if let Some(norm) = out.clicked {
        if app.canvas.cropping {
            let (w, h) = dims;
            let px = (norm.x * w as f32) as u32;
            let py = (norm.y * h as f32) as u32;
            ui.painter().text(
                resp.rect.left_top() + Vec2::new(8.0, 6.0),
                egui::Align2::LEFT_TOP,
                format!("{px} × {py} px  ·  {:.0}%", app.canvas.zoom * 100.0),
                egui::FontId::monospace(10.0),
                Chrome::TEXT_WEAK,
            );
        }
    }
}

fn crop_bar(app: &mut DarkroomApp, ui: &mut Ui) {
    if app.state.crop_aspect_photo != app.state.current {
        app.state.crop_aspect_photo = app.state.current;
        app.state.crop_aspect = 0;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Crop").strong().size(12.0));
        for (i, (name, _)) in CROP_ASPECTS.iter().enumerate() {
            if ui
                .selectable_label(app.state.crop_aspect == i, RichText::new(*name).size(11.0))
                .clicked()
            {
                app.state.crop_aspect = i;
                if let Some((w, h)) = app.current_image_dims() {
                    if let Some(c) = aspect_preset(i, w, h) {
                        app.state.edit_develop(|s| s.crop = c);
                    }
                }
            }
        }
        ui.separator();
        let mut straighten = app
            .state
            .current_settings()
            .map(|s| s.straighten)
            .unwrap_or(0.0);
        if labeled_slider(ui, "Straighten", &mut straighten, -45.0..=45.0, 1, "°") {
            app.state.edit_develop(|s| s.straighten = straighten);
        }
        ui.separator();
        if ui.small_button("Reset").clicked() {
            app.state.edit_develop(|s| {
                s.crop = Crop::default();
                s.straighten = 0.0;
            });
            app.canvas.request_fit();
        }
        if ui.small_button("Done").clicked() {
            app.canvas.cropping = false;
            app.canvas.request_fit();
        }
        if let Some((shots, _)) = app
            .state
            .canvas_key(ProofKind::Standard)
            .map(|k| (k.max_dim, ()))
        {
            ui.label(
                RichText::new(format!("proof ≤ {shots} px"))
                    .weak()
                    .size(10.0),
            );
        }
    });
    ui.separator();
}

// ---------------------------------------------------------------------- thumbnails

/// Format a chip summary for the develop header.
pub fn develop_chip_text(settings: &DevelopSettings) -> String {
    if settings.is_identity() {
        "Unedited".to_string()
    } else if settings.crop.is_full() {
        "Edited".to_string()
    } else {
        "Edited · cropped".to_string()
    }
}

/// Re-exported for the export dialog's format list.
pub fn export_formats() -> [ExportFormat; 3] {
    ExportFormat::ALL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_metrics_reduces_columns_when_narrow() {
        let (cols, w, h) = grid_metrics(1200.0, 4);
        assert_eq!(cols, 4);
        assert!(w > 200.0 && h > w * 0.6);

        // A narrow panel cannot fit four 96px cards, so columns drop.
        let (cols_narrow, w_narrow, _) = grid_metrics(300.0, 4);
        assert!(cols_narrow < 4, "expected fewer columns, got {cols_narrow}");
        assert!(
            w_narrow >= 96.0 - 1.0,
            "cards must stay usable, got {w_narrow}"
        );
        assert!(w_narrow <= 300.0);
    }

    #[test]
    fn letterbox_fits_inside_area_and_centres() {
        let area = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(200.0, 100.0));
        let wide = letterbox(area, 2.0); // 2:1 into a 2:1 box => fills it
        assert!((wide.width() - 200.0).abs() < 1e-3 && (wide.height() - 100.0).abs() < 1e-3);
        assert!((wide.center() - area.center()).length() < 1e-3);

        let tall = letterbox(area, 0.5); // portrait into landscape box => height limited
        assert!((tall.height() - 100.0).abs() < 1e-3);
        assert!((tall.width() - 50.0).abs() < 1e-3);
        assert!(tall.width() <= area.width() + 1e-3);

        // Degenerate input returns the area unchanged rather than NaN geometry.
        assert_eq!(letterbox(area, 0.0), area);
        assert_eq!(letterbox(area, f32::NAN), area);
    }

    #[test]
    fn flag_labels_and_chips() {
        assert_eq!(flag_filter_text(None), "Any flag");
        assert_eq!(flag_filter_text(Some(Flag::Pick)), "Picks");
        assert_eq!(develop_chip_text(&DevelopSettings::default()), "Unedited");
        let edited = DevelopSettings {
            exposure: 1.0,
            ..Default::default()
        };
        assert_eq!(develop_chip_text(&edited), "Edited");
        let cropped = DevelopSettings {
            exposure: 1.0,
            crop: Crop {
                x: 0.1,
                y: 0.1,
                w: 0.5,
                h: 0.5,
            },
            ..Default::default()
        };
        assert!(develop_chip_text(&cropped).contains("cropped"));
    }

    #[test]
    fn thumb_key_uses_thumb_budget() {
        // The state builds the thumbnail key from the same preview budget as the
        // canvas, but always at the small thumbnail size.
        let mut state = crate::app::DarkroomState::new(Default::default());
        let id = state
            .catalog
            .import_file(
                std::path::Path::new("C:/shots/seven.jpg"),
                Default::default(),
                0,
            )
            .unwrap();
        state.refresh_visible();
        let k = state.thumb_key(id).unwrap();
        assert_eq!(k.photo_id, id);
        assert_eq!(k.kind, ProofKind::Thumb);
        assert!(k.max_dim <= 384);
        let canvas = state.canvas_key(ProofKind::Standard).unwrap();
        assert_eq!(canvas.kind, ProofKind::Standard);
        assert_ne!(canvas, k);
    }

    #[test]
    fn section_list_matches_panel_headers() {
        assert_eq!(SECTIONS.len(), 7);
        assert_eq!(SECTIONS[0], "Light");
        assert_eq!(SECTIONS[6], "Presets");
        assert_eq!(export_formats().len(), 3);
    }
}
