//! Rendering: paint a [`Document`] into a pixel buffer, and expose per-object
//! geometry for the on-screen overlay (handles, outlines, anchors).
//!
//! Colours are composited in straight-alpha sRGB. Gradients are evaluated in device
//! space so they always match the rasterized path.

use crate::doc::{Document, FillStroke, PaintStyle, TextObject, VectorObject};
use solis_color::Rgba8;
use solis_geom::stroke::StrokeStyle;
use solis_geom::{Affine, Path, Point};
use solis_image::paint::{self, Paint};
use solis_image::Surface;
use solis_text::{FontDatabase, GlyphCache};

/// Result of compositing: the surface plus timing for the status bar.
pub struct Proof {
    pub surface: Surface,
    pub objects_drawn: usize,
    pub elapsed_ms: u64,
}

/// Render the active artboard at `scale`, from `origin` (document coords) to `size`
/// device pixels. `fonts` may be `None` to skip text.
pub fn render_document(
    doc: &Document,
    fonts: Option<&FontDatabase>,
    cache: &mut GlyphCache,
    scale: f32,
    show_artboard_bg: bool,
) -> Proof {
    let t0 = now_ms();
    let ab = doc.artboard();
    let w = ((ab.width * scale).round() as u32).max(1);
    let h = ((ab.height * scale).round() as u32).max(1);
    let mut surf = Surface::new(w, h);
    if show_artboard_bg && ab.background.a > 0 {
        surf.fill(ab.background);
    }
    let m = Affine::scale(scale, scale).then(Affine::translate(
        -ab.offset_x * scale,
        -ab.offset_y * scale,
    ));
    let mut drawn = 0;
    for obj in &doc.objects {
        if !obj.visible {
            continue;
        }
        if render_object(&mut surf, obj, m, fonts, cache, 1.0) {
            drawn += 1;
        }
    }
    Proof {
        surface: surf,
        objects_drawn: drawn,
        elapsed_ms: now_ms().saturating_sub(t0),
    }
}

/// Composite a single object onto `dst` using the document-to-device transform `m`.
/// Returns true if anything was painted.
pub fn render_object(
    dst: &mut Surface,
    obj: &VectorObject,
    m: Affine,
    fonts: Option<&FontDatabase>,
    cache: &mut GlyphCache,
    group_opacity: f32,
) -> bool {
    if !obj.visible || obj.locked && false {
        return false;
    }
    let opacity = (obj.style.opacity * group_opacity).clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return false;
    }
    let world = obj.world_path().transformed(m);
    let mut painted = false;

    if obj.style.has_fill() {
        let device_paint = device_paint(&obj.style.fill, m);
        paint::fill_path_paint(dst, &world, &device_paint, opacity);
        painted = true;
    }

    if obj.style.stroke.is_visible() {
        let style = StrokeStyle {
            width: obj.style.stroke.width * m.determinant().abs().sqrt().max(0.001),
            join: obj.style.stroke.join,
            cap: obj.style.stroke.cap,
            miter_limit: obj.style.stroke.miter_limit,
        };
        // The outline is stroked, then filled with the stroke paint so gradients work.
        let mut outline = Path::new();
        for poly in world.flatten(0.25) {
            let closed = poly.len() > 2
                && poly
                    .first()
                    .map(|p| p.dist(*poly.last().unwrap()) < 1e-3)
                    .unwrap_or(false);
            let piece = solis_geom::stroke::stroke_polyline(&poly, style, closed);
            outline.subpaths.extend(piece.subpaths);
        }
        if !outline.subpaths.is_empty() {
            let device_paint = device_paint(&obj.style.stroke.paint, m);
            paint::fill_path_paint(dst, &outline, &device_paint, opacity);
            painted = true;
        }
    }

    // Type objects carry their glyphs in `path` (baked at edit time), but if the
    // caller supplies a font database we render live text so wrapping stays crisp.
    if let Some(text) = &obj.text {
        if let Some(fonts) = fonts {
            if render_text_object(dst, obj, text, m, fonts, cache, opacity) {
                painted = true;
            }
        }
    }

    painted
}

fn render_text_object(
    dst: &mut Surface,
    obj: &VectorObject,
    text: &TextObject,
    m: Affine,
    fonts: &FontDatabase,
    cache: &mut GlyphCache,
    opacity: f32,
) -> bool {
    let Some((font_data, face_index)) = solis_text::render::resolve_font(fonts, &text.style) else {
        return false;
    };
    let layout = solis_text::layout::layout_text(
        font_data,
        face_index,
        &text.content,
        &text.style,
        text.max_width,
    );
    let color = obj.style.fill.average_color();
    let scale = m.determinant().abs().sqrt().max(0.001);
    let mut painted = false;
    for run in &layout.runs {
        let baseline = run.ascent;
        for g in &run.glyphs {
            let Some(mask) = cache.get(
                &run.font_data,
                run.face_index,
                g.glyph_id,
                text.style.size * scale,
            ) else {
                continue;
            };
            let doc_pos = Point::new(g.x, g.y + baseline);
            let dev = m.apply(doc_pos);
            let ox = (dev.x + mask.left as f32 * 1.0).round() as i32;
            let oy = (dev.y - mask.top as f32).round() as i32;
            let mut c = color;
            c.a = (c.a as f32 * opacity) as u8;
            solis_text::render::blit_mask(dst, &mask.coverage, mask.width, mask.height, ox, oy, c);
            painted = true;
        }
    }
    painted
}

/// Convert a document-space paint into device coordinates.
fn device_paint<'a>(p: &'a PaintStyle, m: Affine) -> Paint<'a> {
    match p {
        PaintStyle::None => Paint::Solid(Rgba8::TRANSPARENT),
        PaintStyle::Solid(c) => Paint::Solid(*c),
        PaintStyle::Linear { from, to, stops } => Paint::Linear {
            from: m.apply(*from),
            to: m.apply(*to),
            stops: stops.as_slice(),
        },
        PaintStyle::Radial {
            center,
            radius,
            stops,
        } => {
            let c = m.apply(*center);
            let r = *radius * m.determinant().abs().sqrt().max(0.001);
            Paint::Radial {
                center: c,
                radius: r,
                stops: stops.as_slice(),
            }
        }
    }
}

/// Flattened outline of an object in device space, for the on-screen overlay.
pub fn outline_points(obj: &VectorObject, m: Affine) -> Vec<Vec<Point>> {
    obj.world_path().transformed(m).flatten(0.35)
}

/// A single style string for the layers panel.
pub fn style_summary(style: &FillStroke) -> String {
    let mut parts = Vec::new();
    if style.has_fill() {
        parts.push(style.fill.kind_name().to_string());
    }
    if style.stroke.is_visible() {
        if let Some(b) = &style.stroke.brush {
            parts.push(format!("brush {}", b.name));
        } else {
            parts.push(format!("stroke {:.0}", style.stroke.width));
        }
    }
    if parts.is_empty() {
        "no paint".to_string()
    } else {
        parts.join(", ")
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{FillStroke, VectorObject};
    use solis_geom::Rect;

    #[test]
    fn filled_object_paints_pixels() {
        let mut obj = VectorObject::new(1, "sq", Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0)));
        obj.style = FillStroke::filled(Rgba8::new(255, 0, 0, 255));
        let mut dst = Surface::new(20, 20);
        let mut cache = GlyphCache::new(64);
        assert!(render_object(
            &mut dst,
            &obj,
            Affine::IDENTITY,
            None,
            &mut cache,
            1.0
        ));
        let c = dst.get(5, 5);
        assert_eq!((c.r, c.g, c.b), (255, 0, 0));
        // Outside the square stays transparent.
        assert_eq!(dst.get(15, 15).a, 0);
    }

    #[test]
    fn object_opacity_dims_the_result() {
        let mut obj = VectorObject::new(1, "sq", Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0)));
        obj.style = FillStroke::filled(Rgba8::new(0.0 as u8, 0, 0, 255));
        obj.style.fill = PaintStyle::Solid(Rgba8::BLACK);
        obj.style.opacity = 0.5;
        let mut dst = Surface::new(20, 20);
        let mut cache = GlyphCache::new(64);
        render_object(&mut dst, &obj, Affine::IDENTITY, None, &mut cache, 1.0);
        let c = dst.get(5, 5);
        assert!(c.a > 100 && c.a < 160, "alpha {}", c.a);
    }

    #[test]
    fn stroke_only_object_leaves_interior_empty() {
        let mut obj = VectorObject::new(1, "ring", Path::rect(Rect::new(2.0, 2.0, 16.0, 16.0)));
        obj.style = FillStroke::stroked(Rgba8::BLACK, 2.0);
        let mut dst = Surface::new(20, 20);
        let mut cache = GlyphCache::new(64);
        assert!(render_object(
            &mut dst,
            &obj,
            Affine::IDENTITY,
            None,
            &mut cache,
            1.0
        ));
        assert_eq!(dst.get(10, 10).a, 0, "interior transparent");
        assert!(dst.get(2, 10).a > 0, "edge painted");
    }

    #[test]
    fn scale_transform_enlarges_the_shape() {
        let mut obj = VectorObject::new(1, "sq", Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0)));
        obj.style = FillStroke::filled(Rgba8::WHITE);
        let mut dst = Surface::new(40, 40);
        let mut cache = GlyphCache::new(64);
        render_object(
            &mut dst,
            &obj,
            Affine::scale(2.0, 2.0),
            None,
            &mut cache,
            1.0,
        );
        assert_eq!(dst.get(19, 19).a, 255);
        assert_eq!(dst.get(25, 25).a, 0);
    }

    #[test]
    fn hidden_object_paints_nothing() {
        let mut obj = VectorObject::new(1, "sq", Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0)));
        obj.style = FillStroke::filled(Rgba8::WHITE);
        obj.visible = false;
        let mut dst = Surface::new(20, 20);
        let mut cache = GlyphCache::new(64);
        assert!(!render_object(
            &mut dst,
            &obj,
            Affine::IDENTITY,
            None,
            &mut cache,
            1.0
        ));
        assert_eq!(dst.get(5, 5).a, 0);
    }

    #[test]
    fn linear_gradient_varies_across_the_shape() {
        let mut obj = VectorObject::new(1, "g", Path::rect(Rect::new(0.0, 0.0, 100.0, 20.0)));
        obj.style.fill = PaintStyle::Linear {
            from: Point::new(0.0, 0.0),
            to: Point::new(100.0, 0.0),
            stops: vec![(0.0, Rgba8::BLACK), (1.0, Rgba8::WHITE)],
        };
        obj.style.fill_disabled = false;
        let mut dst = Surface::new(100, 20);
        let mut cache = GlyphCache::new(64);
        render_object(&mut dst, &obj, Affine::IDENTITY, None, &mut cache, 1.0);
        let left = dst.get(2, 10);
        let right = dst.get(97, 10);
        assert!(left.r < 40, "left {}", left.r);
        assert!(right.r > 215, "right {}", right.r);
    }

    #[test]
    fn document_render_reports_object_count() {
        let mut doc = Document::new(50.0, 50.0);
        for i in 0..3 {
            let mut o = VectorObject::new(
                0,
                "sq",
                Path::rect(Rect::new(i as f32 * 10.0, 0.0, 8.0, 8.0)),
            );
            o.style = FillStroke::filled(Rgba8::WHITE);
            doc.insert(o, true);
        }
        let mut cache = GlyphCache::new(64);
        let proof = render_document(&doc, None, &mut cache, 1.0, true);
        assert_eq!(proof.objects_drawn, 3);
        assert_eq!(proof.surface.width, 50);
    }

    #[test]
    fn style_summary_describes_paint() {
        assert_eq!(style_summary(&FillStroke::default()), "no paint");
        let s = FillStroke::filled_and_stroked(Rgba8::BLACK, Rgba8::WHITE, 4.0);
        let d = style_summary(&s);
        assert!(d.contains("Solid"), "{d}");
        assert!(d.contains("stroke 4"), "{d}");
    }
}
