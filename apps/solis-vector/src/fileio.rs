//! Project file I/O for Solis Vector.
//!
//! The native format is a single JSON document (`.solisvector`) holding the full
//! editable model. Export paths produce SVG, PDF and raster images.

use crate::doc::{Document, FillStroke, PaintStyle, VectorObject};
use crate::render;
use solis_color::Rgba8;
use solis_geom::{Path, Point, Rect};
use solis_pdf::build::{PathSeg, PdfBuilder};
use solis_text::{FontDatabase, GlyphCache};
use std::path::Path as FsPath;

pub const NATIVE_EXT: &str = "solisvector";

/// Serialize a document to JSON (pretty-printed for diffability).
pub fn save_native(doc: &Document) -> Result<String, String> {
    serde_json::to_string_pretty(doc).map_err(|e| e.to_string())
}

/// Parse a native document.
pub fn load_native(json: &str) -> Result<Document, String> {
    let doc: Document = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if doc.width <= 0.0 || doc.height <= 0.0 || doc.width > 100_000.0 || doc.height > 100_000.0 {
        return Err("invalid document size".into());
    }
    Ok(doc)
}

/// Write the document to disk.
pub fn write_file(path: &FsPath, doc: &Document) -> Result<(), String> {
    let json = save_native(doc)?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

/// Read a document from disk.
pub fn read_file(path: &FsPath) -> Result<Document, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    load_native(&text)
}

// ----------------------------------------------------------------- SVG export

/// Format a number with up to 3 decimals and no trailing zeros.
pub fn fmt_num(v: f32) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

fn color_hex(c: Rgba8) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

fn path_data(path: &Path) -> String {
    let mut d = String::new();
    for sp in &path.subpaths {
        d.push_str(&format!(
            "M {} {} ",
            fmt_num(sp.origin.x),
            fmt_num(sp.origin.y)
        ));
        for v in &sp.verbs {
            let (p1, p2, p3) = (v.p1(), v.p2(), v.p3());
            // A cubic whose controls are collinear with the chord is exported as a line.
            if v.is_line() {
                d.push_str(&format!("L {} {} ", fmt_num(p3.x), fmt_num(p3.y)));
            } else {
                d.push_str(&format!(
                    "C {} {} {} {} {} {} ",
                    fmt_num(p1.x),
                    fmt_num(p1.y),
                    fmt_num(p2.x),
                    fmt_num(p2.y),
                    fmt_num(p3.x),
                    fmt_num(p3.y)
                ));
            }
        }
        if sp.closed {
            d.push('Z');
        }
        d.push(' ');
    }
    d.trim_end().to_string()
}

fn transform_attr(m: solis_geom::Affine) -> String {
    if m.is_identity() {
        String::new()
    } else {
        format!(
            " matrix({} {} {} {} {} {})",
            fmt_num(m.a),
            fmt_num(m.b),
            fmt_num(m.c),
            fmt_num(m.d),
            fmt_num(m.e),
            fmt_num(m.f)
        )
    }
}

/// Export the active artboard as an SVG document. Uses `userSpaceOnUse`
/// gradients so the output is independent of the consuming viewer.
pub fn to_svg(doc: &Document, include_artboard_bg: bool) -> String {
    let ab = doc.artboard();
    let mut defs = String::new();
    let mut body = String::new();
    let mut gid = 0usize;

    if include_artboard_bg && ab.background.a > 0 {
        body.push_str(&format!(
            "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"{}\" fill-opacity=\"{}\"/>\n",
            fmt_num(ab.width),
            fmt_num(ab.height),
            color_hex(ab.background),
            fmt_num(ab.background.a as f32 / 255.0)
        ));
    }

    for obj in &doc.objects {
        if !obj.visible {
            continue;
        }
        let (fill_attr, fill_opacity) = paint_attrs(
            &obj.style.fill,
            &mut defs,
            &mut gid,
            obj.style.fill_disabled,
        );
        let (stroke_attr, stroke_opacity) =
            paint_attrs(&obj.style.stroke.paint, &mut defs, &mut gid, false);
        let mut attrs = String::new();
        attrs.push_str(&format!(" fill=\"{}\"", fill_attr));
        if fill_opacity < 1.0 {
            attrs.push_str(&format!(" fill-opacity=\"{}\"", fmt_num(fill_opacity)));
        }
        if obj.style.stroke.is_visible() {
            attrs.push_str(&format!(" stroke=\"{}\"", stroke_attr));
            attrs.push_str(&format!(
                " stroke-width=\"{}\"",
                fmt_num(obj.style.stroke.width)
            ));
            attrs.push_str(&format!(
                " stroke-linejoin=\"{}\"",
                join_name(obj.style.stroke.join)
            ));
            attrs.push_str(&format!(
                " stroke-linecap=\"{}\"",
                cap_name(obj.style.stroke.cap)
            ));
            if !obj.style.stroke.dash.is_empty() {
                let d: Vec<String> = obj.style.stroke.dash.iter().map(|v| fmt_num(*v)).collect();
                attrs.push_str(&format!(" stroke-dasharray=\"{}\"", d.join(" ")));
            }
            if stroke_opacity < 1.0 {
                attrs.push_str(&format!(" stroke-opacity=\"{}\"", fmt_num(stroke_opacity)));
            }
        }
        if obj.style.opacity < 1.0 {
            attrs.push_str(&format!(" opacity=\"{}\"", fmt_num(obj.style.opacity)));
        }
        attrs.push_str(&format!(
            " transform=\"translate({} {}){}\"",
            fmt_num(-ab.offset_x),
            fmt_num(-ab.offset_y),
            transform_attr(obj.transform)
        ));
        let d = path_data(&obj.path);
        body.push_str(&format!("<path d=\"{}\"{}/>\n", d, attrs));
    }

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {} {}\">\n<title>{}</title>\n<defs>\n{}</defs>\n{}\n</svg>\n",
        fmt_num(ab.width),
        fmt_num(ab.height),
        fmt_num(ab.width),
        fmt_num(ab.height),
        xml_escape(&ab.name),
        defs,
        body.trim_end()
    )
}

fn paint_attrs(
    p: &PaintStyle,
    defs: &mut String,
    gid: &mut usize,
    disabled: bool,
) -> (String, f32) {
    if disabled {
        return ("none".into(), 1.0);
    }
    match p {
        PaintStyle::None => ("none".into(), 1.0),
        PaintStyle::Solid(c) => (color_hex(*c), c.a as f32 / 255.0),
        PaintStyle::Linear { from, to, stops } => {
            let id = format!("grad{}", *gid);
            *gid += 1;
            let mut s = String::new();
            for (t, c) in stops {
                s.push_str(&format!(
                    "<stop offset=\"{}\" stop-color=\"{}\" stop-opacity=\"{}\"/>",
                    fmt_num(t.clamp(0.0, 1.0)),
                    color_hex(*c),
                    fmt_num(c.a as f32 / 255.0)
                ));
            }
            defs.push_str(&format!(
                "<linearGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\">{}</linearGradient>\n",
                id, fmt_num(from.x), fmt_num(from.y), fmt_num(to.x), fmt_num(to.y), s
            ));
            (format!("url(#{id})"), 1.0)
        }
        PaintStyle::Radial {
            center,
            radius,
            stops,
        } => {
            let id = format!("grad{}", *gid);
            *gid += 1;
            let mut s = String::new();
            for (t, c) in stops {
                s.push_str(&format!(
                    "<stop offset=\"{}\" stop-color=\"{}\" stop-opacity=\"{}\"/>",
                    fmt_num(t.clamp(0.0, 1.0)),
                    color_hex(*c),
                    fmt_num(c.a as f32 / 255.0)
                ));
            }
            defs.push_str(&format!(
                "<radialGradient id=\"{}\" gradientUnits=\"userSpaceOnUse\" cx=\"{}\" cy=\"{}\" r=\"{}\">{}</radialGradient>\n",
                id, fmt_num(center.x), fmt_num(center.y), fmt_num(*radius), s
            ));
            (format!("url(#{id})"), 1.0)
        }
    }
}

fn join_name(j: solis_geom::stroke::LineJoin) -> &'static str {
    match j {
        solis_geom::stroke::LineJoin::Miter => "miter",
        solis_geom::stroke::LineJoin::Round => "round",
        solis_geom::stroke::LineJoin::Bevel => "bevel",
    }
}
fn cap_name(c: solis_geom::stroke::LineCap) -> &'static str {
    match c {
        solis_geom::stroke::LineCap::Butt => "butt",
        solis_geom::stroke::LineCap::Round => "round",
        solis_geom::stroke::LineCap::Square => "square",
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ----------------------------------------------------------------- PDF export

/// Export the active artboard to a vector PDF. Fills and strokes are emitted as real
/// PDF path operators (cubic Béziers preserved); gradients fall back to their average
/// solid colour because the builder does not emit shading dictionaries. Brush strokes
/// are expanded to geometry first so they survive the trip.
pub fn to_pdf(doc: &Document, _fonts: Option<&FontDatabase>, _cache: &mut GlyphCache) -> Vec<u8> {
    let ab = doc.artboard();
    let mut b = PdfBuilder::new(ab.width, ab.height);
    b.set_title(&ab.name);
    b.set_author("Solis Vector");
    if ab.background.a > 0 && ab.background != Rgba8::WHITE {
        let c = ab.background.to_f32();
        b.set_fill(c[0], c[1], c[2]);
        b.rect_fill(0.0, 0.0, ab.width, ab.height);
    }
    // PDF origin is bottom-left; the document origin is top-left.
    let map = |p: Point| -> (f32, f32) { (p.x - ab.offset_x, ab.height - (p.y - ab.offset_y)) };
    let convert = |path: &solis_geom::Path| -> Vec<Vec<PathSeg>> {
        let mut out = Vec::new();
        for sp in &path.subpaths {
            let mut segs = Vec::new();
            let mut prev = sp.origin;
            for v in &sp.verbs {
                let end = v.p3();
                let seg = if v.is_line() {
                    PathSeg::line(map(prev), map(end))
                } else {
                    PathSeg::cubic(map(prev), map(v.p1()), map(v.p2()), map(end))
                };
                segs.push(seg);
                prev = end;
            }
            if let Some(last) = segs.last_mut() {
                last.closed = sp.closed;
            }
            if !segs.is_empty() {
                out.push(segs);
            }
        }
        out
    };

    for obj in &doc.objects {
        if !obj.visible {
            continue;
        }
        let world = obj.world_path();
        let even_odd = matches!(world.fill_rule, solis_geom::FillRule::EvenOdd);
        if obj.style.has_fill() {
            let c = obj.style.fill.average_color().to_f32();
            b.set_fill(c[0], c[1], c[2]);
            b.path(&convert(&world), true, even_odd);
        }
        if obj.style.stroke.is_visible() {
            let c = obj.style.stroke.paint.average_color().to_f32();
            b.set_stroke(c[0], c[1], c[2]);
            b.set_line_width(obj.style.stroke.width);
            // Brush strokes are expanded to filled ribbons/stamps rather than stroked.
            if obj.style.stroke.brush.is_some() {
                let mut tmp = obj.clone();
                if crate::ops::expand_brush(&mut tmp) {
                    let w = tmp.world_path();
                    let cc = tmp.style.fill.average_color().to_f32();
                    b.set_fill(cc[0], cc[1], cc[2]);
                    b.path(&convert(&w), true, false);
                }
            } else {
                b.path(&convert(&world), false, even_odd);
            }
        }
    }
    b.finish()
}

/// Export a raster image of the active artboard at `scale` (pixels per document unit).
pub fn to_raster(
    doc: &Document,
    fonts: Option<&FontDatabase>,
    cache: &mut GlyphCache,
    scale: f32,
) -> solis_image::Surface {
    render::render_document(doc, fonts, cache, scale, true).surface
}

/// Export as an encoded image file (PNG/JPEG/etc.) using the shared codec.
pub fn write_raster(
    path: &FsPath,
    doc: &Document,
    fonts: Option<&FontDatabase>,
    cache: &mut GlyphCache,
    scale: f32,
    quality: u8,
) -> Result<(), String> {
    let surf = to_raster(doc, fonts, cache, scale);
    solis_image::codec::save(&surf, path, quality).map_err(|e| e.to_string())
}

/// Build a small preview surface (max `max_dim` pixels) for the navigator.
pub fn preview(
    doc: &Document,
    fonts: Option<&FontDatabase>,
    cache: &mut GlyphCache,
    max_dim: u32,
) -> solis_image::Surface {
    let ab = doc.artboard();
    let scale = (max_dim as f32 / ab.width.max(1.0))
        .min(max_dim as f32 / ab.height.max(1.0))
        .min(4.0);
    render::render_document(doc, fonts, cache, scale.max(0.01), true).surface
}

/// A default document with a demo composition so a new file is not blank.
pub fn starter_document() -> Document {
    let mut doc = Document::new(800.0, 600.0);
    doc.artboards[0].background = Rgba8::new(250, 250, 252, 255);
    let mut bg = VectorObject::new(
        0,
        "Background",
        Path::rect(Rect::new(0.0, 0.0, 800.0, 600.0)),
    );
    bg.style = FillStroke::filled(Rgba8::new(244, 246, 250, 255));
    doc.insert(bg, true);
    let mut circle = VectorObject::new(
        0,
        "Sun",
        Path::ellipse(Point::new(560.0, 190.0), 90.0, 90.0),
    );
    circle.style = FillStroke::filled(Rgba8::new(255, 176, 72, 255));
    doc.insert(circle, true);
    let mut hill = VectorObject::new(
        0,
        "Hill",
        Path::ellipse(Point::new(300.0, 620.0), 420.0, 220.0),
    );
    hill.style = FillStroke::filled(Rgba8::new(72, 140, 110, 255));
    doc.insert(hill, true);
    let mut star_obj = VectorObject::new(0, "Star", Path::new());
    star_obj.live = Some(crate::doc::LiveShape::Star {
        cx: 180.0,
        cy: 160.0,
        r_outer: 70.0,
        r_inner: 30.0,
        points: 5,
        rotation: 0.0,
    });
    star_obj.path = star_obj.live.as_ref().unwrap().to_path();
    star_obj.style = FillStroke::filled_and_stroked(
        Rgba8::new(250, 224, 110, 255),
        Rgba8::new(120, 90, 30, 255),
        3.0,
    );
    doc.insert(star_obj, true);
    doc.active_object = 1;
    doc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{FillStroke, VectorObject};
    use solis_geom::Rect;

    fn doc_with_square() -> Document {
        let mut d = Document::new(100.0, 100.0);
        let mut o = VectorObject::new(0, "sq", Path::rect(Rect::new(10.0, 10.0, 40.0, 30.0)));
        o.style = FillStroke::filled_and_stroked(
            Rgba8::new(255, 0, 0, 255),
            Rgba8::new(0, 0, 255, 255),
            2.0,
        );
        d.insert(o, true);
        d
    }

    #[test]
    fn native_roundtrip_preserves_objects_and_style() {
        let d = doc_with_square();
        let json = save_native(&d).unwrap();
        let back = load_native(&json).unwrap();
        assert_eq!(back.objects.len(), 1);
        assert_eq!(back.width, 100.0);
        assert_eq!(back.objects[0].name, "sq");
        assert_eq!(
            back.objects[0].style.fill,
            PaintStyle::Solid(Rgba8::new(255, 0, 0, 255))
        );
        assert!((back.objects[0].style.stroke.width - 2.0).abs() < 1e-6);
    }

    #[test]
    fn load_native_rejects_invalid_size() {
        let mut d = doc_with_square();
        d.width = 0.0;
        let json = serde_json::to_string(&d).unwrap();
        assert!(load_native(&json).is_err());
    }

    #[test]
    fn svg_contains_expected_structure() {
        let d = doc_with_square();
        let svg = to_svg(&d, true);
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("<svg "));
        assert!(svg.contains("viewBox=\"0 0 100 100\""), "{svg}");
        assert!(svg.contains("fill=\"#ff0000\""), "{svg}");
        assert!(svg.contains("stroke=\"#0000ff\""), "{svg}");
        assert!(svg.contains("stroke-width=\"2\""));
        assert!(svg.contains("M 10 10"));
        assert!(svg.ends_with("</svg>\n"));
    }

    #[test]
    fn svg_gradient_uses_defs_and_url_reference() {
        let mut d = doc_with_square();
        d.objects[0].style.fill = PaintStyle::Linear {
            from: Point::new(0.0, 0.0),
            to: Point::new(100.0, 0.0),
            stops: vec![(0.0, Rgba8::BLACK), (1.0, Rgba8::WHITE)],
        };
        let svg = to_svg(&d, false);
        assert!(svg.contains("<linearGradient id=\"grad0\""), "{svg}");
        assert!(svg.contains("fill=\"url(#grad0)\""), "{svg}");
    }

    #[test]
    fn svg_skips_hidden_objects() {
        let mut d = doc_with_square();
        d.objects[0].visible = false;
        let svg = to_svg(&d, false);
        assert!(!svg.contains("<path"), "{svg}");
    }

    #[test]
    fn fmt_num_trims_zeros() {
        assert_eq!(fmt_num(1.0), "1");
        assert_eq!(fmt_num(1.500), "1.5");
        assert_eq!(fmt_num(-0.0), "0");
        assert_eq!(fmt_num(f32::NAN), "0");
    }

    #[test]
    fn raster_export_has_expected_size() {
        let d = doc_with_square();
        let mut cache = GlyphCache::new(64);
        let surf = to_raster(&d, None, &mut cache, 2.0);
        assert_eq!((surf.width, surf.height), (200, 200));
        assert_eq!(surf.get(60, 40).r, 255);
    }

    #[test]
    fn preview_stays_within_max_dim() {
        let d = doc_with_square();
        let mut cache = GlyphCache::new(64);
        let s = preview(&d, None, &mut cache, 32);
        assert!(s.width <= 32 && s.height <= 32, "{}x{}", s.width, s.height);
    }

    #[test]
    fn starter_document_has_content() {
        let d = starter_document();
        assert!(d.objects.len() >= 4);
        let mut cache = GlyphCache::new(64);
        let proof = render::render_document(&d, None, &mut cache, 0.25, true);
        assert_eq!(proof.objects_drawn, d.objects.len());
        assert!(proof.surface.get(40, 30).a > 0);
    }

    #[test]
    fn pdf_export_starts_with_header() {
        let d = doc_with_square();
        let mut cache = GlyphCache::new(64);
        let bytes = to_pdf(&d, None, &mut cache);
        assert!(bytes.starts_with(b"%PDF-"), "len {}", bytes.len());
    }

    #[test]
    fn xml_escape_handles_special_chars() {
        assert_eq!(xml_escape("a<b>&\"c\""), "a&lt;b&gt;&amp;&quot;c&quot;");
    }
}
