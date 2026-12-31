//! End-to-end smoke tests: the real application, driven headlessly.
//!
//! The per-module unit tests all operate on the document and operation layers
//! directly. They would keep passing even if a panel stopped calling the engine,
//! which is exactly the kind of breakage a user notices first. These tests drive
//! [`CanvasApp::frame_ui`] — the literal body of `eframe::App::ui` — through
//! `egui::Context::run_ui`, with a real window-sized screen rect and real pointer
//! events, and then assert on the document.
//!
//! No GPU or window is needed: egui's tessellation is never rasterized here.

use crate::state::{self, DOC_EXT};
use crate::tools::Tool;
use crate::ui::CanvasApp;
use solis_color::Rgba8;
use solis_ui::project::ProjectHost;

/// A fixed screen so panel layout is deterministic across machines.
const SCREEN: egui::Vec2 = egui::vec2(1440.0, 900.0);

fn app() -> (egui::Context, CanvasApp) {
    let ctx = egui::Context::default();
    let mut app = CanvasApp::with_context(&ctx);
    // Use a private settings/config scope so a developer's real preferences and
    // recovery journals cannot make the test flaky or destructive.
    app.host = ProjectHost::new("SolisCanvasTest", DOC_EXT);
    app.host.autosave_interval_ms = 0;
    (ctx, app)
}

fn raw_input(events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
        events,
        ..Default::default()
    }
}

/// Run `n` frames, applying `events` to the first one.
///
/// A headless pass has no renderer, so the texture uploads it emits are
/// discarded explicitly instead of being dropped unapplied (which epaint
/// treats as a bug and panics on).
fn run(app: &mut CanvasApp, ctx: &egui::Context, n: usize, events: Vec<egui::Event>) {
    for i in 0..n {
        let input = raw_input(if i == 0 { events.clone() } else { Vec::new() });
        let mut out = ctx.run_ui(input, |ui| app.frame_ui(ui));
        out.textures_delta.clear();
    }
}

/// One frame carrying a single batch of events (for multi-frame gestures).
fn step_events(app: &mut CanvasApp, ctx: &egui::Context, events: Vec<egui::Event>) {
    let input = raw_input(events);
    let mut out = ctx.run_ui(input, |ui| app.frame_ui(ui));
    out.textures_delta.clear();
}
fn pixel(app: &CanvasApp, x: u32, y: u32) -> Rgba8 {
    match &app.host.doc.layers[app.host.doc.active_layer].kind {
        crate::doc::LayerKind::Raster(buf) => buf.surface().get(x, y),
        crate::doc::LayerKind::Solid(c) => *c,
        _ => Rgba8::TRANSPARENT,
    }
}

#[test]
fn frames_render_without_panicking() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 3, Vec::new());
    // The default document is a white canvas; the app must not have emptied it.
    assert!(a.host.doc.width > 0 && a.host.doc.height > 0);
    assert!(!a.host.doc.layers.is_empty());
}

#[test]
fn default_document_is_a_usable_canvas() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    assert_eq!(a.host.doc.width, 1280);
    assert_eq!(a.host.doc.height, 800);
    // A new document must contain at least one paintable layer to paint on.
    assert!(
        a.host.doc.layers.iter().any(|l| matches!(
            l.kind,
            crate::doc::LayerKind::Raster(_) | crate::doc::LayerKind::Solid(_)
        )),
        "a new document has no paintable layer, so no tool can paint"
    );
    assert_eq!(a.host.doc.active_layer, 0);
}

#[test]
fn brush_stroke_changes_pixels() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());

    // Fit the view so document coordinates are predictable, then find where the
    // canvas actually is on screen.
    a.state.tool = Tool::Brush;
    a.state.brush.color = Rgba8::new(255, 0, 0, 255);
    a.state.brush.brush.size = 40.0;
    a.state.fit_pending = true;
    run(&mut a, &ctx, 1, Vec::new());

    let view = a.canvas.viewport_rect();
    assert!(
        view.width() > 100.0 && view.height() > 100.0,
        "canvas viewport was never laid out ({view:?})"
    );
    let doc_w = a.host.doc.width;
    let doc_h = a.host.doc.height;
    let center = a.canvas.doc_to_screen(
        egui::pos2(doc_w as f32 / 2.0, doc_h as f32 / 2.0),
        view,
        doc_w,
        doc_h,
    );

    let before = pixel(&a, 640, 400);
    let events = vec![
        egui::Event::PointerMoved(center),
        egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
        egui::Event::PointerButton {
            pos: center,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        },
    ];
    run(&mut a, &ctx, 3, events);

    let after = pixel(&a, 640, 400);
    assert_ne!(
        before, after,
        "a brush click on the canvas did not change a single pixel - the canvas \
         is not wired to the brush engine"
    );
    assert!(
        after.r > 200 && after.g < 60,
        "expected red paint at the click point, found {after:?}"
    );
}

#[test]
fn brush_click_records_undo_history() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    a.state.tool = Tool::Brush;
    a.state.brush.color = Rgba8::new(0, 0, 255, 255);
    a.state.brush.brush.size = 30.0;
    a.state.fit_pending = true;
    run(&mut a, &ctx, 1, Vec::new());

    let view = a.canvas.viewport_rect();
    let p = a.canvas.doc_to_screen(
        egui::pos2(500.0, 400.0),
        view,
        a.host.doc.width,
        a.host.doc.height,
    );
    let events = vec![
        egui::Event::PointerMoved(p),
        egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
        egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        },
    ];
    run(&mut a, &ctx, 3, events);
    assert!(
        a.host.dirty || a.host.undo.can_undo(),
        "painting did not mark the document dirty or push undo history"
    );
}

/// Click at a document point through the real canvas input path.
fn click_doc(a: &mut CanvasApp, ctx: &egui::Context, x: f32, y: f32) {
    let view = a.canvas.viewport_rect();
    let p = a
        .canvas
        .doc_to_screen(egui::pos2(x, y), view, a.host.doc.width, a.host.doc.height);
    run(
        a,
        ctx,
        3,
        vec![
            egui::Event::PointerMoved(p),
            egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
            egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
        ],
    );
}

#[test]
fn bucket_fill_floods_the_layer() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    a.state.fit_pending = true;
    run(&mut a, &ctx, 1, Vec::new());
    a.state.tool = Tool::Fill;
    a.state.brush.color = Rgba8::new(0, 200, 0, 255);
    a.prefs.wand_tolerance = 32.0;
    click_doc(&mut a, &ctx, 300.0, 300.0);
    run(&mut a, &ctx, 1, Vec::new());
    let c = pixel(&a, 300, 300);
    assert!(
        c.g > 150 && c.r < 80,
        "bucket fill did not flood the clicked area (got {c:?})"
    );
}

#[test]
fn rectangle_selection_limits_a_fill() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    a.state.fit_pending = true;
    run(&mut a, &ctx, 1, Vec::new());
    // Drag a selection rectangle.
    a.state.tool = Tool::RectSelect;
    let view = a.canvas.viewport_rect();
    let p0 = a.canvas.doc_to_screen(
        egui::pos2(100.0, 100.0),
        view,
        a.host.doc.width,
        a.host.doc.height,
    );
    let p1 = a.canvas.doc_to_screen(
        egui::pos2(300.0, 300.0),
        view,
        a.host.doc.width,
        a.host.doc.height,
    );
    step_events(&mut a, &ctx, vec![egui::Event::PointerMoved(p0)]);
    step_events(
        &mut a,
        &ctx,
        vec![egui::Event::PointerButton {
            pos: p0,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }],
    );
    for i in 1..=4 {
        let t = i as f32 / 4.0;
        step_events(
            &mut a,
            &ctx,
            vec![egui::Event::PointerMoved(p0 + (p1 - p0) * t)],
        );
    }
    step_events(
        &mut a,
        &ctx,
        vec![egui::Event::PointerButton {
            pos: p1,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }],
    );
    run(&mut a, &ctx, 1, Vec::new());
    assert!(
        a.host.doc.selection.is_some(),
        "dragging a marquee created no selection"
    );

    // Fill inside the selection: inside must change, outside must not.
    a.state.tool = Tool::Fill;
    a.state.brush.color = Rgba8::new(255, 0, 255, 255);
    a.prefs.wand_tolerance = 32.0;
    let before_out = pixel(&a, 600, 500);
    click_doc(&mut a, &ctx, 200.0, 200.0);
    run(&mut a, &ctx, 1, Vec::new());
    let inside = pixel(&a, 200, 200);
    let outside = pixel(&a, 600, 500);
    assert!(
        inside.r > 200 && inside.b > 200 && inside.g < 60,
        "the fill inside the selection did not apply (got {inside:?})"
    );
    assert_eq!(outside, before_out, "the fill leaked outside the selection");
}

#[test]
fn gradient_tool_writes_a_ramp() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    a.state.fit_pending = true;
    run(&mut a, &ctx, 1, Vec::new());
    a.state.tool = Tool::Gradient;
    a.state.brush.color = Rgba8::new(0, 0, 0, 255);
    let view = a.canvas.viewport_rect();
    let p0 = a.canvas.doc_to_screen(
        egui::pos2(100.0, 400.0),
        view,
        a.host.doc.width,
        a.host.doc.height,
    );
    let p1 = a.canvas.doc_to_screen(
        egui::pos2(900.0, 400.0),
        view,
        a.host.doc.width,
        a.host.doc.height,
    );
    step_events(&mut a, &ctx, vec![egui::Event::PointerMoved(p0)]);
    step_events(
        &mut a,
        &ctx,
        vec![egui::Event::PointerButton {
            pos: p0,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }],
    );
    for i in 1..=4 {
        let t = i as f32 / 4.0;
        step_events(
            &mut a,
            &ctx,
            vec![egui::Event::PointerMoved(p0 + (p1 - p0) * t)],
        );
    }
    step_events(
        &mut a,
        &ctx,
        vec![egui::Event::PointerButton {
            pos: p1,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }],
    );
    run(&mut a, &ctx, 1, Vec::new());
    let left = pixel(&a, 120, 400);
    let right = pixel(&a, 880, 400);
    assert!(
        (left.r as i32 - right.r as i32).abs() > 40,
        "the gradient produced no ramp (left {left:?}, right {right:?})"
    );
}

#[test]
fn tool_names_are_unique_and_indexed() {
    // The tool bar is generated from `Tool::ALL`; a duplicate or missing entry
    // would show up as a dead button for the user.
    let names: Vec<&str> = Tool::ALL.iter().map(|t| t.name()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), names.len(), "duplicate tool names: {names:?}");
}

#[test]
fn help_entries_are_present_and_non_empty() {
    let entries = state::help_entries();
    assert!(!entries.is_empty(), "the offline user guide is empty");
    for e in &entries {
        assert!(!e.title.trim().is_empty());
        assert!(
            !e.body.trim().is_empty(),
            "help topic {:?} has an empty body",
            e.title
        );
    }
}

#[test]
fn the_on_screen_proof_reflects_an_edit() {
    // The canvas draws `proof()`, not the document directly. If an edit did not
    // invalidate the proof the user would see a stale image while every
    // document-level test still passed.
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    a.state.fit_pending = true;
    run(&mut a, &ctx, 1, Vec::new());
    let before = a.proof().expect("no proof was built").get(640, 400);

    // Paint red through the real canvas gesture path.
    a.state.tool = Tool::Brush;
    a.state.brush.color = Rgba8::new(255, 0, 0, 255);
    a.state.brush.brush.size = 40.0;
    let view = a.canvas.viewport_rect();
    let center = a.canvas.doc_to_screen(
        egui::pos2(640.0, 400.0),
        view,
        a.host.doc.width,
        a.host.doc.height,
    );
    run(
        &mut a,
        &ctx,
        3,
        vec![
            egui::Event::PointerMoved(center),
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
            egui::Event::PointerButton {
                pos: center,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            },
        ],
    );
    run(&mut a, &ctx, 1, Vec::new());
    let after = a.proof().expect("the proof disappeared").get(640, 400);
    assert_ne!(
        before, after,
        "the proof the canvas draws was not rebuilt after an edit, so the user \
         would still see the old image"
    );
    assert!(
        after.r > 200 && after.g < 60,
        "expected red in the proof, found {after:?}"
    );
}

#[test]
fn an_edit_is_visible_in_the_composited_proof_not_just_the_layer() {
    // A raster layer edit must reach the composite. This is the difference
    // between "the brush wrote to a buffer" and "the user sees the brush".
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    // Force the proof to exist and record what the layer looked like.
    let _ = a.composite_full();
    let before = a.proof().map(|p| p.get(100, 100));
    assert!(before.is_some());
    a.dispatch("filter.invert", &ctx);
    run(&mut a, &ctx, 1, Vec::new());
    let after = a.proof().map(|p| p.get(100, 100)).unwrap();
    assert_ne!(
        before.unwrap(),
        after,
        "inverting the layer did not change the composited proof"
    );
}
