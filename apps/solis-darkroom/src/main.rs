//! Solis Darkroom — non-destructive photo catalog and RAW developer
//! (a Lightroom Classic alternative).
//!
//! Modules:
//! * [`catalog`]  — persistent JSON catalog: photos, ratings, flags, labels, keywords.
//! * [`develop`]  — non-destructive edit stack (basic, curve, split toning, HSL, detail, crop).
//! * [`presets`]  — built-in looks + user presets on disk.
//! * [`library`]  — recursive import scanning, EXIF/RAW metadata, original decoding.
//! * [`preview`]  — bounded LRU proof cache + background proof worker thread.
//! * [`export`]   — background batch export to JPEG / PNG / TIFF.
//! * [`app`]      — testable application state (selection, copy/paste, sync, virtual copies).
//! * [`ui`]       — eframe entry point, menus, shortcuts, status bar.
//! * [`panels`]   — toolbar, filmstrip/library grid, develop panel, centre canvas.
//! * [`canvas_view`] — zoom/pan canvas with before/after split and crop overlay.
//! * [`dialogs`]  — export, preferences, save-preset, known-limitations windows.
//! * [`textures`] — GPU texture cache for proofs and histograms.
//! * [`help`]     — offline user guide and the honest limitations list.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod canvas_view;
mod catalog;
mod develop;
mod dialogs;
mod export;
mod help;
mod library;
mod panels;
mod presets;
mod preview;
#[cfg(test)]
mod smoke;
mod textures;
mod ui;

use solis_core::settings::config_dir;

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Solis Darkroom")
        .with_inner_size([1500.0, 920.0])
        .with_min_inner_size([1024.0, 640.0])
        .with_app_id("org.solis.darkroom");
    if let Some(icon) = solis_ui::branding::window_icon("darkroom") {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let _ = config_dir("Solis Darkroom");
    eframe::run_native(
        "Solis Darkroom",
        options,
        Box::new(|cc| Ok(Box::new(ui::DarkroomApp::new(cc)))),
    )
}
