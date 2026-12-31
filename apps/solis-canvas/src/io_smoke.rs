//! File I/O tests: save, reload, export.
//!
//! These cover the paths where a bug costs the user their work: the native
//! project format, layered PSD export, and raster export.

use crate::state::DOC_EXT;
use crate::ui::CanvasApp;
use solis_color::Rgba8;
use solis_image::codec::Format;
use solis_image::Surface;
use solis_ui::project::ProjectHost;

fn scratch(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("solis-canvas-io-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn app() -> (egui::Context, CanvasApp) {
    let ctx = egui::Context::default();
    let mut a = CanvasApp::with_context(&ctx);
    a.host = ProjectHost::new("SolisCanvasIoTest", DOC_EXT);
    a.host.autosave_interval_ms = 0;
    (ctx, a)
}

/// Paint a solid block so exports have something distinguishable in them.
fn paint_block(a: &mut CanvasApp, color: Rgba8) {
    let id = a.host.doc.alloc_id();
    let surf = Surface::filled(64, 64, color);
    a.host
        .doc
        .add_layer(crate::doc::Layer::raster(id, "Block", surf), true);
}

#[test]
fn project_roundtrips_through_the_native_format() {
    let dir = scratch("native");
    let path = dir.join(format!("project.{DOC_EXT}"));
    let (_ctx, mut a) = app();
    paint_block(&mut a, Rgba8::new(200, 40, 40, 255));
    let layers = a.host.doc.layers.len();

    a.host.save_to(&path).expect("save_to failed");
    assert!(path.exists(), "save_to reported success but wrote no file");

    let mut b = CanvasApp::with_context(&egui::Context::default());
    b.host = ProjectHost::new("SolisCanvasIoTest", DOC_EXT);
    b.host.open_from(&path).expect("open_from failed");
    assert_eq!(
        b.host.doc.layers.len(),
        layers,
        "layers were lost on reload"
    );
    assert_eq!((b.host.doc.width, b.host.doc.height), (1280, 800));
    // Pixel content must survive, not just the layer count.
    let orig = a.host.doc.layers[0].clone();
    let back = b.host.doc.layers[0].clone();
    match (&orig.kind, &back.kind) {
        (crate::doc::LayerKind::Raster(x), crate::doc::LayerKind::Raster(y)) => {
            assert_eq!(
                x.surface().get(10, 10),
                y.surface().get(10, 10),
                "pixels changed"
            );
        }
        _ => panic!("the layer kind changed across save/load"),
    }
}

#[test]
fn png_export_writes_the_composited_image() {
    let dir = scratch("png");
    let path = dir.join("out.png");
    let (_ctx, mut a) = app();
    paint_block(&mut a, Rgba8::new(0, 128, 255, 255));
    a.run_export(path.clone(), Format::Png, 100, 1.0);

    assert!(
        path.exists(),
        "run_export reported success but wrote no file"
    );
    let bytes = std::fs::read(&path).unwrap();
    let img = solis_image::codec::decode(&bytes, None).expect("the exported PNG does not decode");
    assert_eq!((img.width, img.height), (1280, 800));
}

#[test]
fn export_scale_changes_the_output_size() {
    let dir = scratch("scale");
    let path = dir.join("half.png");
    let (_ctx, mut a) = app();
    a.run_export(path.clone(), Format::Png, 100, 0.5);
    let bytes = std::fs::read(&path).unwrap();
    let img = solis_image::codec::decode(&bytes, None).unwrap();
    assert_eq!(
        (img.width, img.height),
        (640, 400),
        "a 0.5x export should be half the document size"
    );
}

#[test]
fn psd_export_produces_a_psd_signature() {
    let dir = scratch("psd");
    let path = dir.join("out.psd");
    let (_ctx, mut a) = app();
    paint_block(&mut a, Rgba8::new(10, 200, 10, 255));
    // Exercise the same layer-conversion and writer the export command uses.
    let fonts = a.fonts.clone();
    let layers = crate::doc::to_psd_layers(&a.host.doc, fonts.as_deref(), &mut a.glyphs);
    let composite = a.composite_full();
    let bytes =
        solis_image::psd::write_psd(a.host.doc.width, a.host.doc.height, &layers, &composite)
            .expect("PSD encode failed");
    std::fs::write(&path, &bytes).unwrap();
    assert!(
        bytes.starts_with(b"8BPS"),
        "the export does not start with the PSD magic"
    );
    assert_eq!(&bytes[4..6], &[0, 1], "unexpected PSD version");
    assert!(bytes.len() > 1024, "PSD is only {} bytes", bytes.len());

    // It must also be readable by our own PSD reader, which is the check that
    // catches a writer that emits a header but garbles the layer records.
    let doc = solis_image::psd::read_psd(&bytes).expect("the exported PSD does not parse");
    assert_eq!(doc.width, a.host.doc.width);
    assert_eq!(doc.height, a.host.doc.height);
    assert!(!doc.layers.is_empty(), "the PSD contains no layers");
}
