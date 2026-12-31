//! End-to-end tests: the real Darkroom application driven headlessly.
//!
//! The module-level tests exercise the catalog, the develop stack and the export
//! encoder in isolation. They cannot catch the failure that matters to a user:
//! a panel or menu that never reaches those engines. These tests drive
//! [`DarkroomApp::frame_ui`] — the body of `eframe::App::ui` — through
//! `egui::Context::run_ui`, and take a real PNG from disk all the way through
//! import, develop and export to a real file on disk.

use crate::app::{Dialog, Module, Preferences};
use crate::catalog::{Catalog, Flag};
use crate::ui::DarkroomApp;
use std::path::PathBuf;

const SCREEN: egui::Vec2 = egui::vec2(1500.0, 920.0);

/// A private scratch directory per test, so no developer config or catalog is
/// touched and runs cannot interfere with each other.
fn scratch(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("solis-darkroom-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("could not create the scratch directory");
    dir
}

fn app(tag: &str) -> (egui::Context, DarkroomApp, PathBuf) {
    let dir = scratch(tag);
    let ctx = egui::Context::default();
    let mut a = DarkroomApp::with_context(&ctx);
    // Point the app at the scratch directory instead of the real config dirs.
    a.prefs_path = dir.join("preferences.json");
    a.catalog_path = dir.join("catalog.json");
    a.state = crate::app::DarkroomState::new(Preferences::default());
    (ctx, a, dir)
}

fn step(app: &mut DarkroomApp, ctx: &egui::Context, events: Vec<egui::Event>) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.frame_ui(ui));
    out.textures_delta.clear();
}

fn run(app: &mut DarkroomApp, ctx: &egui::Context, n: usize) {
    for _ in 0..n {
        step(app, ctx, Vec::new());
    }
}

/// Write a small but genuinely photographic PNG (gradient plus a colour patch)
/// so the develop stack has real tonal range to work with.
fn write_test_png(dir: &PathBuf) -> PathBuf {
    let (w, h) = (160u32, 120u32);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let r = (x * 255 / w) as u8;
            let g = (y * 255 / h) as u8;
            // A saturated patch in the middle so colour maths is exercised.
            let in_patch = (60..100).contains(&x) && (40..80).contains(&y);
            data.extend_from_slice(&[r, g, if in_patch { 40 } else { 180 }, 255]);
        }
    }
    let surface = solis_image::Surface::from_rgba(w, h, data);
    let path = dir.join("test-photo.png");
    solis_image::codec::save(&surface, &path, 90).expect("could not write the test PNG");
    path
}

/// Import through the app's real import path and wait for the worker to finish.
fn import_and_wait(a: &mut DarkroomApp, ctx: &egui::Context, png: PathBuf) {
    a.import_paths(vec![png]);
    for _ in 0..600 {
        run(a, ctx, 1);
        if !a.state.importing && a.state.catalog.len() > 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!(
        "import worker never finished (catalog len {})",
        a.state.catalog.len()
    );
}

#[test]
fn frames_render_without_panicking() {
    let (ctx, mut a, _dir) = app("frames");
    run(&mut a, &ctx, 4);
    assert!(!a.state.importing);
}

#[test]
fn importing_a_real_file_adds_it_to_the_catalog() {
    let (ctx, mut a, dir) = app("import");
    let png = write_test_png(&dir);
    run(&mut a, &ctx, 2);
    import_and_wait(&mut a, &ctx, png.clone());

    assert_eq!(
        a.state.catalog.len(),
        1,
        "importing a real PNG through the app added {} photos, expected 1 - the \
         import path is not wired to the catalog",
        a.state.catalog.len()
    );
    let photo = a.state.catalog.photos.first().expect("no photo record");
    assert_eq!(photo.path, png, "the catalog recorded the wrong path");
    assert_eq!((photo.meta.width, photo.meta.height), (160, 120));
}

#[test]
fn a_develop_edit_changes_the_requested_proof() {
    // The develop stack must actually change what the canvas asks to render
    // through the app's own request path, not just in the engine's unit tests.
    let (ctx, mut a, dir) = app("develop");
    let png = write_test_png(&dir);
    run(&mut a, &ctx, 2);
    import_and_wait(&mut a, &ctx, png);
    let id = a.state.catalog.photos[0].id;
    a.state.select_only(id);
    a.state.module = Module::Develop;

    let before = a
        .canvas_proof_request()
        .expect("the canvas never asked for a proof");
    a.state.catalog.get_mut(id).unwrap().develop.exposure = 1.5;
    let after = a
        .canvas_proof_request()
        .expect("the canvas stopped asking for a proof");
    assert_ne!(
        before.0, after.0,
        "changing exposure did not change the requested proof key, so the \
         canvas would keep showing the old image"
    );
}

#[test]
fn rating_and_flagging_round_trip_through_the_catalog() {
    let (ctx, mut a, dir) = app("rating");
    let png = write_test_png(&dir);
    run(&mut a, &ctx, 2);
    import_and_wait(&mut a, &ctx, png);
    let id = a.state.catalog.photos[0].id;
    a.state.select_only(id);
    assert_eq!(a.state.set_rating(5), 1, "set_rating touched no photo");
    assert_eq!(a.state.set_flag(Flag::Pick), 1, "set_flag touched no photo");
    assert_eq!(a.state.catalog.get(id).unwrap().rating, 5);
    assert_eq!(a.state.catalog.get(id).unwrap().flag, Flag::Pick);
}

#[test]
fn export_writes_a_real_file() {
    let (ctx, mut a, dir) = app("export");
    let png = write_test_png(&dir);
    run(&mut a, &ctx, 2);
    import_and_wait(&mut a, &ctx, png);
    let id = a.state.catalog.photos[0].id;
    a.state.select_only(id);

    let out_dir = dir.join("out");
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut opts = a.state.prefs.export.clone();
    opts.format = crate::export::ExportFormat::Jpeg;
    opts.quality = 90;
    opts.output_dir = out_dir.clone();
    opts.filename_pattern = "{name}-{index}".to_string();
    a.state.prefs.export = opts.clone();
    a.state.export_selection_only = true;
    a.start_export();

    let mut wrote = None;
    for _ in 0..900 {
        run(&mut a, &ctx, 1);
        if let Some(entry) = std::fs::read_dir(&out_dir).unwrap().next() {
            wrote = Some(entry.unwrap().path());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let out = wrote.unwrap_or_else(|| {
        panic!(
            "exporting through the app wrote nothing to {}",
            out_dir.display()
        )
    });
    let bytes = std::fs::read(&out).unwrap();
    assert!(
        bytes.len() > 512,
        "exported file is only {} bytes",
        bytes.len()
    );
    let decoded = solis_image::codec::decode(&bytes, None).expect("exported JPEG does not decode");
    assert_eq!((decoded.width, decoded.height), (160, 120));
}

#[test]
fn dialogs_open_without_panicking() {
    let (ctx, mut a, _dir) = app("dialogs");
    for d in [
        Dialog::Export,
        Dialog::Preferences,
        Dialog::SavePreset,
        Dialog::None,
    ] {
        a.state.dialog = d;
        run(&mut a, &ctx, 3);
    }
}

#[test]
fn help_is_available_offline() {
    let entries = crate::help::help_entries();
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
fn catalog_survives_a_save_and_reload_from_disk() {
    // The catalog is the user's whole library; losing ratings, keywords or the
    // develop settings on reload would be the worst bug this app can have.
    let (ctx, mut a, dir) = app("disk");
    let png = write_test_png(&dir);
    run(&mut a, &ctx, 2);
    import_and_wait(&mut a, &ctx, png.clone());
    let id = a.state.catalog.photos[0].id;
    a.state.select_only(id);
    a.state.set_rating(4);
    a.state.set_flag(Flag::Pick);
    a.state
        .catalog
        .get_mut(id)
        .unwrap()
        .keywords
        .push("sunset".into());
    a.state.catalog.get_mut(id).unwrap().develop.exposure = 0.75;
    let path = dir.join("catalog.json");
    a.state
        .catalog
        .save_to(&path)
        .expect("the catalog could not be saved");
    assert!(path.exists(), "save_to reported success but wrote no file");

    let back = Catalog::load_from(&path).expect("the catalog could not be reloaded");
    assert_eq!(back.len(), 1, "the reloaded catalog lost the photo");
    let p = back.get(id).expect("the photo id changed across save/load");
    assert_eq!(p.rating, 4, "the rating was lost");
    assert_eq!(p.flag, Flag::Pick, "the flag was lost");
    assert!(p.has_keyword("sunset"), "the keyword was lost");
    assert!(
        (p.develop.exposure - 0.75).abs() < 1e-4,
        "the develop edit was lost"
    );
    assert_eq!(p.path, png, "the source path was lost");
}

#[test]
fn catalog_roundtrips_through_json() {
    let (ctx, mut a, dir) = app("roundtrip");
    let png = write_test_png(&dir);
    run(&mut a, &ctx, 2);
    import_and_wait(&mut a, &ctx, png);
    let id = a.state.catalog.photos[0].id;
    a.state.select_only(id);
    a.state.set_rating(3);
    a.state
        .catalog
        .get_mut(id)
        .unwrap()
        .keywords
        .push("sunset".into());
    let json = serde_json::to_string(&a.state.catalog).expect("catalog did not serialize");
    let back: Catalog = serde_json::from_str(&json).expect("catalog did not deserialize");
    assert_eq!(back.len(), a.state.catalog.len());
    assert_eq!(back.get(id).unwrap().rating, 3);
    assert!(back.get(id).unwrap().has_keyword("sunset"));
}
