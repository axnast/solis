//! Solis Canvas — layered raster image editor (Photoshop-class alternative).
//!
//! Features: layers/groups/masks/clipping, adjustment layers, 19 blend modes,
//! selections, brushes, gradients, fills, shapes, text layers, filters, plugin
//! filters, RAW/HDR import, PSD import/export, undo/redo, autosave/recovery.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod canvas_ui;
mod dialogs;
mod doc;
#[cfg(test)]
mod io_smoke;
#[cfg(test)]
mod menu_smoke;
mod ops;
mod panels;
#[cfg(test)]
mod smoke;
mod state;
mod tools;
mod ui;

use solis_core::settings::config_dir;

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Solis Canvas")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([960.0, 600.0])
        .with_app_id("org.solis.canvas");
    if let Some(icon) = solis_ui::branding::window_icon("canvas") {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let _ = config_dir("Solis Canvas");
    eframe::run_native(
        "Solis Canvas",
        options,
        Box::new(|cc| Ok(Box::new(ui::CanvasApp::new(cc)))),
    )
}
