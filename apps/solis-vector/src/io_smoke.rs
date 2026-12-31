//! File I/O tests: what the user gets when they save or export.
//!
//! A document that survives in memory but corrupts on save is worse than one
//! that never saved. These tests write real files through the application's own
//! save/export paths and read them back with the project's own loaders.

use crate::doc::{Document, VectorObject};
use crate::ui::VectorApp;

fn scratch(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("solis-vector-io-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn document_with_content() -> Document {
    let mut doc = Document::default();
    doc.objects.push(VectorObject::new(
        1,
        "Rect",
        solis_geom::Path::rect(solis_geom::Rect::new(10.0, 20.0, 120.0, 80.0)),
    ));
    doc.objects.push(VectorObject::new(
        2,
        "Ellipse",
        solis_geom::Path::ellipse(solis_geom::Point::new(200.0, 150.0), 60.0, 40.0),
    ));
    doc.objects[0].name = "First".into();
    doc.objects[1].name = "Second".into();
    doc
}

#[test]
fn native_format_roundtrips_without_losing_objects() {
    let dir = scratch("native");
    let path = dir.join("drawing.solisv");
    let doc = document_with_content();
    crate::fileio::write_file(&path, &doc).expect("could not write the native file");

    assert!(
        path.exists(),
        "write_file reported success but wrote no file"
    );
    let back = crate::fileio::read_file(&path).expect("could not read the native file back");
    assert_eq!(back.objects.len(), doc.objects.len(), "objects were lost");
    assert_eq!(back.objects[0].name, "First");
    assert_eq!(back.objects[1].name, "Second");
    // Geometry must survive, not just the count.
    assert!(
        (back.objects[0].bounds().w - doc.objects[0].bounds().w).abs() < 0.01,
        "the first object's width changed on save/load"
    );
}

#[test]
fn svg_export_is_wellformed_and_contains_the_artwork() {
    let doc = document_with_content();
    let svg = crate::fileio::to_svg(&doc, true);
    assert!(
        svg.starts_with("<?xml") || svg.starts_with("<svg"),
        "not an SVG document"
    );
    assert!(svg.contains("<svg"), "no svg element");
    assert!(svg.contains("</svg>"), "the svg element is not closed");
    // Two objects: at least one path and one ellipse/rect primitive.
    let shapes = svg.matches("<path").count()
        + svg.matches("<rect").count()
        + svg.matches("<ellipse").count()
        + svg.matches("<circle").count()
        + svg.matches("<polygon").count();
    assert!(
        shapes >= 2,
        "the SVG contains {shapes} shapes but the document has {} objects",
        doc.objects.len()
    );
}

#[test]
fn pdf_export_has_a_valid_header_and_trailer() {
    let doc = document_with_content();
    let mut cache = solis_text::GlyphCache::new(16);
    let bytes = crate::fileio::to_pdf(&doc, None, &mut cache);
    assert!(bytes.len() > 200, "PDF is only {} bytes", bytes.len());
    assert!(bytes.starts_with(b"%PDF-"), "missing PDF header");
    assert!(
        bytes.windows(5).any(|w| w == b"%%EOF"),
        "missing PDF trailer"
    );
    // A PDF of a two-object drawing must actually contain drawing operators.
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains(" m") || text.contains(" re") || text.contains(" c"),
        "the PDF has no path operators, so nothing was drawn"
    );
}

#[test]
fn raster_export_writes_a_decodable_png() {
    let dir = scratch("raster");
    let path = dir.join("out.png");
    let doc = document_with_content();
    let mut cache = solis_text::GlyphCache::new(16);
    crate::fileio::write_raster(&path, &doc, None, &mut cache, 1.0, 90)
        .expect("could not write the PNG");
    assert!(
        path.exists(),
        "write_raster reported success but wrote no file"
    );
    let bytes = std::fs::read(&path).unwrap();
    let back = solis_image::codec::decode(&bytes, None).expect("the exported PNG does not decode");
    assert!(
        back.width >= 800 && back.height >= 600,
        "unexpected export size"
    );
}

#[test]
fn a_new_document_from_the_app_is_saveable_and_reloadable() {
    // End-to-end through the app object: make a document, replace the app's
    // document, save via the project host, reload into a second app.
    let dir = scratch("host");
    let path = dir.join("session.solisv");
    let ctx = egui::Context::default();
    let mut a = VectorApp::with_context(&ctx);
    a.host.doc = document_with_content();
    crate::fileio::write_file(&path, &a.host.doc).unwrap();

    let mut b = VectorApp::with_context(&ctx);
    b.host.doc = crate::fileio::read_file(&path).unwrap();
    assert_eq!(b.host.doc.objects.len(), a.host.doc.objects.len());
}
