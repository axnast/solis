//! End-to-end tests: the real Vector application driven headlessly.
//!
//! The per-module tests exercise geometry and path operations directly. Since a
//! GUI app can compile, pass those, and still be completely unwired, these tests
//! run [`VectorApp::frame_ui`] through `egui::Context::run_ui` with synthetic
//! pointer input and assert on the document.

use crate::doc::Document;
use crate::ui::VectorApp;
use solis_ui::project::ProjectHost;

const SCREEN: egui::Vec2 = egui::vec2(1440.0, 900.0);

fn app() -> (egui::Context, VectorApp) {
    let ctx = egui::Context::default();
    let mut a = VectorApp::with_context(&ctx);
    a.host = ProjectHost::new("SolisVectorTest", crate::state::DOC_EXT);
    a.host.autosave_interval_ms = 0;
    (ctx, a)
}

fn step(app: &mut VectorApp, ctx: &egui::Context, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.frame_ui(ui));
    // A headless pass has no renderer, so discard the texture uploads instead of
    // dropping them unapplied (epaint treats that as a bug and panics).
    out.textures_delta.clear();
}

fn run(app: &mut VectorApp, ctx: &egui::Context, n: usize, events: Vec<egui::Event>) {
    for i in 0..n {
        step(app, ctx, if i == 0 { events.clone() } else { Vec::new() });
    }
}

/// Drive a real mouse drag: press, move across several frames, release.
///
/// egui only reports `drag_started`/`dragged`/`drag_stopped` when the button is
/// held across frames with movement, so a single frame that presses and releases
/// is a click, not a drag.
fn drag(app: &mut VectorApp, ctx: &egui::Context, from: egui::Pos2, to: egui::Pos2) {
    step(
        app,
        ctx,
        vec![
            egui::Event::PointerMoved(from),
            egui::Event::PointerButton {
                pos: from,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        ],
    );
    for i in 1..=4 {
        let t = i as f32 / 4.0;
        step(
            app,
            ctx,
            vec![egui::Event::PointerMoved(from + (to - from) * t)],
        );
    }
    step(
        app,
        ctx,
        vec![egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }],
    );
    step(app, ctx, Vec::new());
}

#[test]
fn frames_render_without_panicking() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 3, Vec::new());
    assert!(a.host.doc.artboard().width > 0.0);
}

#[test]
fn new_document_starts_empty() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    // A brand-new illustration has no objects. (A starter sample would be a
    // legitimate design choice, but then it must be *documented* as a sample.)
    assert_eq!(a.host.doc.objects.len(), 0);
}

#[test]
fn dragging_draws_a_shape() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    a.state.tool = crate::state::Tool::Rect;
    a.state.fit_pending = true;
    run(&mut a, &ctx, 1, Vec::new());

    let view = a.canvas.viewport_rect();
    assert!(view.width() > 50.0, "canvas never laid out");
    let (w, h) = (a.host.doc.artboard().width, a.host.doc.artboard().height);
    let p0 = a
        .canvas
        .doc_to_screen(egui::pos2(w * 0.3, h * 0.3), view, w as u32, h as u32);
    let p1 = a
        .canvas
        .doc_to_screen(egui::pos2(w * 0.7, h * 0.7), view, w as u32, h as u32);

    drag(&mut a, &ctx, p0, p1);
    assert!(
        !a.host.doc.objects.is_empty(),
        "dragging a shape on the canvas created no object - the canvas is not \
         wired to the drawing tools"
    );
}

#[test]
fn undo_reverts_a_drawn_object() {
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    a.state.tool = crate::state::Tool::Rect;
    a.state.fit_pending = true;
    run(&mut a, &ctx, 1, Vec::new());
    let view = a.canvas.viewport_rect();
    let (w, h) = (a.host.doc.artboard().width, a.host.doc.artboard().height);
    let p0 = a
        .canvas
        .doc_to_screen(egui::pos2(20.0, 20.0), view, w as u32, h as u32);
    let p1 = a
        .canvas
        .doc_to_screen(egui::pos2(120.0, 120.0), view, w as u32, h as u32);
    drag(&mut a, &ctx, p0, p1);
    let drawn = a.host.doc.objects.len();
    assert!(drawn > 0, "no object was drawn, so undo cannot be tested");
    assert!(a.host.undo());
    assert!(
        a.host.doc.objects.len() < drawn,
        "undo did not remove the object that was just drawn"
    );
}

#[test]
fn help_is_available_offline() {
    let entries = crate::state::help_entries();
    assert!(!entries.is_empty(), "the offline user guide is empty");
    for e in &entries {
        assert!(!e.title.trim().is_empty(), "a help topic has no title");
        assert!(
            !e.body.trim().is_empty(),
            "help topic {:?} has an empty body",
            e.title
        );
    }
}

#[test]
fn document_roundtrips_through_json() {
    // Saving and reopening must preserve the document; a broken round-trip is a
    // data-loss bug that no unit test of the geometry layer would catch.
    let (ctx, mut a) = app();
    run(&mut a, &ctx, 2, Vec::new());
    a.host.doc.objects.push(crate::doc::VectorObject::new(
        1,
        "rect",
        solis_geom::Path::rect(solis_geom::Rect::new(0.0, 0.0, 64.0, 32.0)),
    ));
    let json = serde_json::to_string(&a.host.doc).expect("document did not serialize");
    let back: Document = serde_json::from_str(&json).expect("document did not deserialize");
    assert_eq!(back.objects.len(), a.host.doc.objects.len());
    assert_eq!(back.artboard().width, a.host.doc.artboard().width);
}
