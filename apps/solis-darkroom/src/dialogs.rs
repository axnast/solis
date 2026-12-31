//! Floating dialogs: export, preferences, save-preset and the honest "Known
//! limitations" window.

use crate::app::Dialog;
use crate::export::{render_filename, ExportFormat, ExportSettings};
use crate::library::format_bytes;
use crate::panels::export_formats;
use crate::preview::PreviewBudget;
use crate::ui::{Chrome, DarkroomApp};
use egui::{RichText, Ui};
use solis_ui::widgets::kv_row;

pub fn show_all(app: &mut DarkroomApp, ctx: &egui::Context) {
    export_dialog(app, ctx);
    preferences_dialog(app, ctx);
    save_preset_dialog(app, ctx);
    limitations_window(app, ctx);
}

// --------------------------------------------------------------------------- export

fn export_dialog(app: &mut DarkroomApp, ctx: &egui::Context) {
    if app.state.dialog != Dialog::Export {
        return;
    }
    let mut open = true;
    let mut start: Option<ExportSettings> = None;
    let ids: Vec<u64> = app.state.target_ids();
    let visible_count = app.state.visible.len();
    let selected_count = ids.len();
    let first_stem = ids
        .first()
        .and_then(|id| app.state.catalog.get(*id))
        .map(|p| crate::export::source_stem(&p.path))
        .unwrap_or_else(|| "photo".to_string());
    let first_rating = ids
        .first()
        .and_then(|id| app.state.catalog.get(*id))
        .map(|p| p.rating)
        .unwrap_or(0);

    egui::Window::new("Export")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_size([460.0, 380.0])
        .show(ctx, |ui| {
            let mut opts = app.state.prefs.export.clone().sanitized();

            ui.label(RichText::new("Photos").strong());
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut app.state.export_selection_only,
                    true,
                    format!("Selected ({selected_count})"),
                );
                ui.selectable_value(
                    &mut app.state.export_selection_only,
                    false,
                    format!("All visible ({visible_count})"),
                );
            });
            ui.separator();

            ui.label(RichText::new("Format").strong());
            ui.horizontal(|ui| {
                for f in export_formats() {
                    ui.selectable_value(&mut opts.format, f, f.name());
                }
            });
            if opts.format == ExportFormat::Jpeg {
                ui.add(egui::Slider::new(&mut opts.quality, 1..=100).text("JPEG quality"));
            } else {
                ui.label(
                    RichText::new("Lossless output — quality setting is ignored.")
                        .weak()
                        .size(11.0),
                );
            }

            ui.separator();
            ui.label(RichText::new("Size").strong());
            ui.horizontal(|ui| {
                let mut limited = opts.max_long_edge > 0;
                if ui.checkbox(&mut limited, "Limit long edge").changed() {
                    opts.max_long_edge = if limited { 2048 } else { 0 };
                }
                ui.add_enabled(
                    limited,
                    egui::Slider::new(&mut opts.max_long_edge, 256..=8192).text("px"),
                );
            });

            ui.separator();
            ui.label(RichText::new("File naming").strong());
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut opts.filename_pattern)
                        .hint_text("{name}-{index}")
                        .desired_width(240.0),
                );
                hint(ui, "tokens: {name} {index} {rating}");
            });
            let preview = render_filename(&opts.filename_pattern, &first_stem, 1, first_rating);
            ui.label(
                RichText::new(format!("Preview: {preview}.{}", opts.format.extension()))
                    .monospace()
                    .size(11.0)
                    .color(Chrome::ACCENT),
            );
            ui.checkbox(
                &mut opts.overwrite,
                "Overwrite existing files (otherwise auto-number)",
            );

            ui.separator();
            ui.label(RichText::new("Destination").strong());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if opts.output_dir.as_os_str().is_empty() {
                        "(no folder chosen)".to_string()
                    } else {
                        opts.output_dir.display().to_string()
                    })
                    .monospace()
                    .size(11.0),
                );
            });
            ui.horizontal(|ui| {
                if ui.button("Choose folder…").clicked() {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_title("Export destination")
                        .pick_folder()
                    {
                        opts.output_dir = dir;
                    }
                }
                if !opts.output_dir.as_os_str().is_empty() && ui.button("Open folder").clicked() {
                    let _ = open_in_file_manager(&opts.output_dir);
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                let ready = !opts.output_dir.as_os_str().is_empty();
                ui.add_enabled_ui(ready, |ui| {
                    if ui.button("Export").clicked() {
                        start = Some(opts.clone());
                    }
                });
                if !ready {
                    ui.label(
                        RichText::new("Choose a destination folder to export.")
                            .color(Chrome::DANGER)
                            .size(11.0),
                    );
                }
                if ui.button("Close").clicked() {
                    start = None;
                    ui.close();
                }
            });
        });

    if let Some(opts) = start {
        app.begin_export(opts);
        app.state.dialog = Dialog::None;
    } else if !open {
        app.state.dialog = Dialog::None;
    }
}

fn open_in_file_manager(dir: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(dir)
            .spawn()
            .map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(dir)
            .spawn()
            .map(|_| ())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map(|_| ())
    }
}

// ---------------------------------------------------------------------- preferences

fn preferences_dialog(app: &mut DarkroomApp, ctx: &egui::Context) {
    if app.state.dialog != Dialog::Preferences {
        return;
    }
    let mut open = true;
    let mut changed = false;
    let config = solis_core::settings::config_dir("Solis Darkroom");
    let preset_dir = crate::presets::PresetStore::default_dir();

    egui::Window::new("Preferences")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_size([440.0, 360.0])
        .show(ctx, |ui| {
            ui.label(RichText::new("Proofs").strong());
            ui.horizontal(|ui| {
                ui.label("Long edge");
                let mut edge = app.state.prefs.preview.long_edge;
                egui::ComboBox::from_id_salt("pref-long-edge")
                    .width(100.0)
                    .selected_text(format!("{edge} px"))
                    .show_ui(ui, |ui| {
                        for c in PreviewBudget::CHOICES {
                            ui.selectable_value(&mut edge, c, format!("{c} px"));
                        }
                    });
                if edge != app.state.prefs.preview.long_edge {
                    app.state.prefs.preview.long_edge = edge;
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                let mut mb = app.state.prefs.preview.cache_mb;
                if ui
                    .add(egui::Slider::new(&mut mb, 64..=2048).text("Cache MB"))
                    .changed()
                {
                    app.state.prefs.preview.cache_mb = mb;
                    changed = true;
                }
            });
            let b = &app.state.prefs.preview;
            hint(ui, &b.label());
            ui.label(
                RichText::new(format!(
                    "≈ {} proof(s) fit in the cache at this budget ({}/proof).",
                    b.proofs_that_fit(),
                    format_bytes(b.bytes_per_proof() as u64)
                ))
                .weak()
                .size(11.0),
            );
            ui.separator();

            ui.label(RichText::new("Library").strong());
            ui.horizontal(|ui| {
                let mut cols = app.state.prefs.grid_columns;
                if ui
                    .add(egui::Slider::new(&mut cols, 2..=8).text("Grid columns"))
                    .changed()
                {
                    app.state.prefs.grid_columns = cols;
                    changed = true;
                }
            });
            ui.separator();

            ui.label(RichText::new("Storage").strong());
            kv_row(ui, "Config folder", &config.display().to_string());
            kv_row(ui, "Catalog", &app.catalog_path.display().to_string());
            kv_row(ui, "Presets", &preset_dir.display().to_string());
            ui.label(
                RichText::new("All files are plain JSON on this computer. Nothing is uploaded.")
                    .weak()
                    .size(11.0),
            );
            ui.separator();

            ui.horizontal(|ui| {
                if ui.button("Save catalog now").clicked() {
                    app.save_catalog();
                }
                if ui.button("Reload presets").clicked() {
                    app.state.preset_store =
                        Some(crate::presets::PresetStore::new(preset_dir.clone()));
                    app.state.status = "Reloaded presets".into();
                }
                if ui.button("Close").clicked() {
                    ui.close();
                }
            });
        });

    if changed {
        // Rebuild the cache at the new budget (existing proofs stay; eviction happens
        // on the next insert).
        app.state.cache.budget_bytes = app.state.prefs.preview.cache_bytes().max(1);
        app.save_prefs();
    }
    if !open {
        app.state.dialog = Dialog::None;
    }
}

// ---------------------------------------------------------------------- save preset

fn save_preset_dialog(app: &mut DarkroomApp, ctx: &egui::Context) {
    if app.state.dialog != Dialog::SavePreset {
        return;
    }
    let mut open = true;
    let mut save = false;
    let mut cancel = false;
    let mut error: Option<String> = None;
    let _ = &mut error;

    egui::Window::new("Save user preset")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_size([380.0, 160.0])
        .show(ctx, |ui| {
            ui.label("Preset name");
            let resp = ui.add(
                egui::TextEdit::singleline(&mut app.state.preset_name)
                    .hint_text("e.g. Warm street")
                    .desired_width(320.0),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                save = true;
            }
            if let Some(store) = &app.state.preset_store {
                let typed = app.state.preset_name.trim();
                if !typed.is_empty() {
                    if store.has_user_preset(typed) {
                        ui.label(
                            RichText::new("A user preset with this name exists and will be overwritten.")
                                .color(Chrome::STAR)
                                .size(11.0),
                        );
                    } else if store.find(typed).map(|p| p.builtin).unwrap_or(false) {
                        ui.label(
                            RichText::new(
                                "This name matches a built-in preset; a user preset with the same name is \
                                 listed separately and does not replace the built-in.",
                            )
                            .color(Chrome::STAR)
                            .size(11.0),
                        );
                    }
                }
                if !store.errors.is_empty() {
                    ui.label(RichText::new(format!("{} preset file(s) failed to load.", store.errors.len())).color(Chrome::DANGER).size(11.0));
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!app.state.preset_name.trim().is_empty(), |ui| {
                    if ui.button("Save").clicked() {
                        save = true;
                    }
                });
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
            if let Some(e) = &error {
                ui.label(RichText::new(e).color(Chrome::DANGER).size(11.0));
            }
        });

    if save {
        let name = app.state.preset_name.trim().to_string();
        if let Some(settings) = app.state.current_settings() {
            let dir = crate::presets::PresetStore::default_dir();
            if app.state.preset_store.is_none() {
                app.state.preset_store = Some(crate::presets::PresetStore::new(dir));
            }
            if let Some(store) = app.state.preset_store.as_mut() {
                match store.save(&name, &settings) {
                    Ok(path) => {
                        app.state.status = format!("Saved preset “{name}” -> {}", path.display());
                        app.state.notice = Some((format!("Saved preset “{name}”"), true));
                        app.state.preset_name.clear();
                        app.state.dialog = Dialog::None;
                    }
                    Err(e) => {
                        app.state.notice = Some((format!("Preset save failed: {e}"), false));
                        app.state.dialog = Dialog::None;
                    }
                }
            }
        } else {
            app.state.notice = Some(("Save preset: no photo selected".into(), false));
            app.state.dialog = Dialog::None;
        }
    } else if cancel || !open {
        app.state.dialog = Dialog::None;
    }
}

// --------------------------------------------------------------------- limitations

fn limitations_window(app: &mut DarkroomApp, ctx: &egui::Context) {
    if !app.limitations_visible() {
        return;
    }
    let mut open = true;
    egui::Window::new("Known limitations")
        .open(&mut open)
        .resizable(true)
        .collapsible(false)
        .default_size([600.0, 520.0])
        .show(ctx, |ui| {
            ui.label(
                RichText::new(
                    "Solis Darkroom is honest about what it does not do. Everything below is a real \
                     limitation of this build, not a placeholder for a hidden feature.",
                )
                .weak()
                .size(11.0),
            );
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (title, body) in crate::help::limitations() {
                    ui.label(RichText::new(title).strong().size(12.5));
                    ui.label(RichText::new(body).size(11.5));
                    ui.add_space(8.0);
                }
                ui.separator();
                ui.label(RichText::new("Not in this build at all").strong().size(12.5));
                for line in [
                    "Print, Book, Slideshow and Web modules",
                    "Collections and smart collections (use the filter bar instead)",
                    "Local adjustment brushes, radial/graduated filters, range masks, sky/people masks",
                    "HDR/Panorama merge, focus stacking, super resolution",
                    "Plugins, SDK, shared catalogs, cloud sync, mobile apps",
                    "Writing ratings/keywords back to XMP sidecars or JPEG metadata",
                ] {
                    ui.label(RichText::new(format!("• {line}")).size(11.5));
                }
            });
        });
    if !open {
        app.set_limitations_visible(false);
    }
}

// -------------------------------------------------------------------- helper widgets

/// Small right-aligned hint used by dialogs (kept public for reuse in panels).
pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).weak().size(11.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_filename_preview_matches_render_filename() {
        // The dialog shows a preview using the same pure function the exporter uses.
        let pattern = "{name}_{rating}_{index}";
        let shown = render_filename(pattern, "DSC_1", 1, 3);
        assert_eq!(shown, "DSC_1_3_1");
        let with_bad_chars = render_filename("{name}", "a:b*c", 1, 0);
        assert_eq!(with_bad_chars, "a_b_c");
    }

    #[test]
    fn limitations_content_is_not_empty() {
        let lims = crate::help::limitations();
        assert!(lims.len() >= 8);
        assert!(lims.iter().any(|(t, _)| t.contains("RAW")));
    }

    #[test]
    fn hint_text_is_small_helper() {
        // `hint` is a pure widget call; make sure it runs in a headless egui pass.
        let ctx = egui::Context::default();
        let out = ctx.run_ui(egui::RawInput::default(), |ui| {
            hint(ui, "example hint");
        });
        // Headless runs do not own a renderer, so the texture delta must be cleared
        // before the output is dropped (epaint debug assertion).
        let mut out = out;
        out.textures_delta.clear();
    }
}
