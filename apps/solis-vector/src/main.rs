//! Solis Vector — Bézier vector illustration editor (Illustrator-class alternative).
//!
//! Real, working features in this build:
//!
//! * Vector document model: layers, groups, live shapes (rect/ellipse/polygon/star/
//!   line/spiral/arc), Bézier paths, text objects, gradients, dashes, brush strokes,
//!   blend/opacity, multiple artboards, guides.
//! * Pathfinder booleans (unite / minus front / intersect / exclude / divide) on real
//!   geometry, outline stroke, expand brush, expand dashes, release live shape.
//! * Eight built-in vector brushes rendered as ribbon, calligraphic or scattered stamps.
//! * Pen / curvature / pencil / paintbrush / knife / direct-selection anchor editing.
//! * Text on path, wrapped type, and glyph-to-outline baking (no font needed to export).
//! * Export: SVG (gradients, dashes, caps, joins, transforms), vector PDF (real cubic
//!   path operators), and raster PNG/JPEG/TIFF/WebP/BMP at any scale.
//! * Undo/redo with byte accounting, autosave + crash recovery, offline help.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod canvas_ui;
mod dialogs;
mod doc;
mod fileio;
#[cfg(test)]
mod io_smoke;
mod ops;
mod panels;
mod render;
#[cfg(test)]
mod smoke;
mod state;
mod text;
mod ui;

use solis_core::settings::config_dir;

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Solis Vector")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([960.0, 600.0])
        .with_app_id("org.solis.vector");
    if let Some(icon) = solis_ui::branding::window_icon("vector") {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let _ = config_dir("Solis Vector");
    eframe::run_native(
        "Solis Vector",
        options,
        Box::new(|cc| Ok(Box::new(ui::VectorApp::new(cc)))),
    )
}
