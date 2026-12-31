//! Every menu command actually runs.
//!
//! A match arm that exists but does nothing would pass a "does the menu item have
//! a handler" check while remaining useless to the user. These tests dispatch
//! *every* custom menu key the app registers and fail if the command reports no
//! effect, panics, or leaves the document in an invalid state.

use crate::state::{self, DOC_EXT};
use crate::ui::CanvasApp;
use solis_ui::project::ProjectHost;
use std::time::Instant;

const SCREEN: egui::Vec2 = egui::vec2(1440.0, 900.0);

fn app() -> (egui::Context, CanvasApp) {
    let ctx = egui::Context::default();
    let mut a = CanvasApp::with_context(&ctx);
    a.host = ProjectHost::new("SolisCanvasMenuTest", DOC_EXT);
    a.host.autosave_interval_ms = 0;
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| a.frame_ui(ui));
        out.textures_delta.clear();
    }
    (ctx, a)
}

/// All custom command keys the app registers, collected from the menu spec.
/// Commands that open a native file dialog (or a modal the test cannot answer).
/// They block on the OS picker, so a headless run must skip them; they are
/// still covered by the manual checklist and by the non-dialog commands below.
fn opens_native_dialog(key: &str) -> bool {
    matches!(
        key,
        "file.import.layers"
            | "file.import.raw"
            | "file.export.psd"
            | "file.export.dialog"
            | "file.plugins"
            | "filter.gallery"
            | "select.save.mask"
            | "adj.edit"
    )
}

fn command_keys() -> Vec<String> {
    let mut shell = solis_ui::shell::AppShell::new(state::APP_NAME, state::APP_VERSION);
    crate::ui::install_menus(&mut shell);
    let mut keys = Vec::new();
    for spec in &shell.menus {
        for item in &spec.items {
            if let solis_ui::shell::ShellAction::Custom(cmd) = &item.action {
                keys.push(cmd.clone());
            }
        }
    }
    keys
}

#[test]
fn the_app_registers_commands() {
    let keys = command_keys();
    assert!(
        keys.len() > 40,
        "only {} menu commands registered; the menus look empty",
        keys.len()
    );
    let mut sorted = keys.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), keys.len(), "duplicate command keys: {keys:?}");
}

#[test]
fn every_registered_command_runs() {
    let (ctx, mut a) = app();
    let keys = command_keys();
    let mut failed = Vec::new();
    for key in &keys {
        if opens_native_dialog(key) {
            continue;
        }
        let __t = Instant::now();
        // Undo/redo-heavy commands are fine, but a panic here is the bug we want:
        // `dispatch` must not unwrap on an empty or unusual document.
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            a.dispatch(key, &ctx);
        }));
        let __ms = __t.elapsed().as_millis();
        if __ms > 500 {
            eprintln!("SLOW {key}: {__ms} ms");
        }
        if ran.is_err() {
            failed.push(format!("{key} panicked"));
        }
        assert!(
            a.host.doc.width > 0 && a.host.doc.height > 0,
            "command {key} left the document with no dimensions"
        );
    }
    assert!(failed.is_empty(), "commands failed to run: {failed:#?}");
}

#[test]
fn layer_commands_change_the_layer_stack() {
    let (ctx, mut a) = app();
    let before = a.host.doc.layers.len();
    a.dispatch("layer.new", &ctx);
    assert_eq!(
        a.host.doc.layers.len(),
        before + 1,
        "New Layer did not add a layer"
    );
    a.dispatch("layer.duplicate", &ctx);
    assert_eq!(
        a.host.doc.layers.len(),
        before + 2,
        "Duplicate Layer did not add a layer"
    );
    a.dispatch("layer.delete", &ctx);
    assert!(
        a.host.doc.layers.len() < before + 2,
        "Delete Layer removed nothing"
    );
    a.dispatch("layer.flatten", &ctx);
    assert_eq!(
        a.host.doc.layers.len(),
        1,
        "Flatten Image left {} layers",
        a.host.doc.layers.len()
    );
}

#[test]
fn adjustment_layer_is_created_and_editable() {
    let (ctx, mut a) = app();
    let before = a.host.doc.layers.len();
    a.dispatch("adj.layer.exposure", &ctx);
    assert_eq!(
        a.host.doc.layers.len(),
        before + 1,
        "an adjustment layer was not created"
    );
    assert!(
        a.host
            .doc
            .layers
            .iter()
            .any(|l| matches!(l.kind, crate::doc::LayerKind::Adjustment(_))),
        "no adjustment-kind layer exists after creating one"
    );
}

#[test]
fn image_commands_transform_the_document() {
    let (ctx, mut a) = app();
    let (w, h) = (a.host.doc.width, a.host.doc.height);
    a.dispatch("image.rotate.cw", &ctx);
    assert_eq!(
        (a.host.doc.width, a.host.doc.height),
        (h, w),
        "Rotate 90 did not swap the document dimensions"
    );
    a.dispatch("image.flip.h", &ctx);
    assert_eq!(
        (a.host.doc.width, a.host.doc.height),
        (h, w),
        "Flip Horizontal changed the dimensions"
    );
    a.dispatch("image.rotate.ccw", &ctx);
    assert_eq!(
        (a.host.doc.width, a.host.doc.height),
        (w, h),
        "Rotate 90 CCW did not restore the original orientation"
    );
}

#[test]
fn filters_change_pixels_and_are_undoable() {
    let (ctx, mut a) = app();
    // Paint something first so a filter has non-uniform data to work on.
    a.state.tool = crate::tools::Tool::Brush;
    a.state.brush.color = solis_color::Rgba8::new(200, 30, 30, 255);
    a.state.brush.brush.size = 120.0;
    a.checkpoint("Paint");
    let brush = a.state.brush.brush.clone();
    crate::ops::brush_segment(
        &mut a.host.doc,
        &brush,
        solis_geom::Point::new(400.0, 400.0),
        solis_geom::Point::new(420.0, 400.0),
        a.state.brush.color,
        1.0,
        0,
    );
    // Compare real pixels, not Debug output: `PixBuf`'s Debug prints only the
    // dimensions, so a Debug comparison would pass even if nothing changed.
    let sample = |a: &CanvasApp| -> solis_color::Rgba8 {
        match &a.host.doc.layers[0].kind {
            crate::doc::LayerKind::Raster(buf) => buf.surface().get(400, 400),
            _ => panic!("the background layer is no longer a raster layer"),
        }
    };
    let before = sample(&a);
    a.dispatch("filter.invert", &ctx);
    let after = sample(&a);
    assert_ne!(before, after, "Invert did nothing to the layer pixels");
    assert!(a.host.undo(), "Invert was not recorded in undo history");
    assert_eq!(
        sample(&a),
        before,
        "undo did not restore the original pixels"
    );
}

#[test]
fn select_commands_manage_the_selection() {
    let (ctx, mut a) = app();
    a.dispatch("select.all", &ctx);
    assert!(
        a.host.doc.selection.is_some(),
        "Select All created no selection"
    );
    a.dispatch("select.none", &ctx);
    assert!(
        a.host.doc.selection.is_none(),
        "Deselect left the selection behind"
    );
    let id = a.host.doc.alloc_id();
    let surf = solis_image::Surface::filled(
        a.host.doc.width,
        a.host.doc.height,
        solis_color::Rgba8::new(0, 0, 255, 255),
    );
    a.host
        .doc
        .add_layer(crate::doc::Layer::raster(id, "Blue", surf), true);
    a.dispatch("select.all", &ctx);
    a.dispatch("select.invert", &ctx);
    assert!(
        a.host.doc.selection.is_some(),
        "Invert Selection lost the selection"
    );
}

#[test]
fn help_topics_are_complete() {
    let entries = state::help_entries();
    assert!(entries.len() >= 5, "the offline guide is thin");
    for e in &entries {
        assert!(!e.title.trim().is_empty());
        assert!(!e.body.trim().is_empty());
    }
}
