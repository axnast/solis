//! Text-on-path and outline-to-vector-path conversion.

use crate::layout::{path_position, TextRun};
use solis_geom::path::{Path, PathVerb, SubPath};
use solis_geom::{Affine, Point};
use ttf_parser::OutlineBuilder;

/// Convert a shaped run to vector outlines (for SVG/PDF export and vector text).
pub fn run_to_path(run: &TextRun, tolerance: f32) -> Path {
    let mut out = Path::new();
    let face = match ttf_parser::Face::parse(&run.font_data, run.face_index) {
        Ok(f) => f,
        Err(_) => return out,
    };
    // Glyph positions are in pixels; raw outlines are in font units. The scale
    // between the two is `size / units_per_em` (see `shape_line`).
    let scale = run.size / run.units_per_em;
    for g in &run.glyphs {
        let mut builder = PathBuilder {
            subpaths: Vec::new(),
            cur: None,
            tol: tolerance.max(0.05),
        };
        let _ = face.outline_glyph(ttf_parser::GlyphId(g.glyph_id), &mut builder);
        // `close` does not push the contour, so flush it explicitly. Without this,
        // glyphs whose outline is a single contour (H, T, E, ...) lose everything.
        let contours = builder.finish();
        for sp in contours {
            let transformed = SubPath {
                origin: Point::new(g.x + sp.origin.x * scale, g.y - sp.origin.y * scale),
                verbs: sp
                    .verbs
                    .iter()
                    .map(|v| {
                        let tf = |x: f32, y: f32| Point::new(g.x + x * scale, g.y - y * scale);
                        let a = tf(v.start.0, v.start.1);
                        let c1 = tf(v.c1.0, v.c1.1);
                        let c2 = tf(v.c2.0, v.c2.1);
                        let b = tf(v.end.0, v.end.1);
                        PathVerb::cubic(a, c1, c2, b)
                    })
                    .collect(),
                closed: sp.closed,
            };
            out.subpaths.push(transformed);
        }
    }
    out
}

/// Lay out a text run along a polyline (text on path).
pub fn layout_on_path(run: &TextRun, points: &[Point], start_offset: f32) -> Vec<(u16, Affine)> {
    let mut out = Vec::new();
    let mut dist = start_offset;
    for g in &run.glyphs {
        if let Some((p, angle)) = path_position(points, dist) {
            let m = Affine::translate(p.x, p.y).then(Affine::rotate(angle));
            out.push((g.glyph_id, m));
        }
        dist += g.advance;
    }
    out
}

struct PathBuilder {
    subpaths: Vec<SubPath>,
    cur: Option<SubPath>,
    tol: f32,
}

impl OutlineBuilder for PathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        if let Some(sp) = self.cur.take() {
            self.subpaths.push(sp);
        }
        self.cur = Some(SubPath::start(Point::new(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        if let Some(sp) = self.cur.as_mut() {
            sp.line_to(Point::new(x, y));
        }
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        if let Some(sp) = self.cur.as_mut() {
            let start = sp.current();
            let p1 = Point::new(x1, y1);
            let p2 = Point::new(x, y);
            // Elevate quadratic to cubic.
            let c1 = start.lerp(p1, 2.0 / 3.0);
            let c2 = p2.lerp(p1, 2.0 / 3.0);
            sp.cubic_to(c1, c2, p2);
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        if let Some(sp) = self.cur.as_mut() {
            sp.cubic_to(Point::new(x1, y1), Point::new(x2, y2), Point::new(x, y));
        }
    }
    fn close(&mut self) {
        if let Some(sp) = self.cur.as_mut() {
            sp.close();
        }
    }
}

impl PathBuilder {
    fn finish(mut self) -> Vec<SubPath> {
        if let Some(sp) = self.cur.take() {
            self.subpaths.push(sp);
        }
        self.subpaths
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn on_path_produces_transforms() {
        let run = TextRun {
            font_data: std::sync::Arc::new(Vec::new()),
            face_index: 0,
            units_per_em: 1000.0,
            size: 10.0,
            glyphs: vec![
                crate::layout::PositionedGlyph {
                    glyph_id: 1,
                    x: 0.0,
                    y: 0.0,
                    advance: 10.0,
                    cluster: 0,
                },
                crate::layout::PositionedGlyph {
                    glyph_id: 2,
                    x: 10.0,
                    y: 0.0,
                    advance: 10.0,
                    cluster: 1,
                },
            ],
            width: 20.0,
            height: 10.0,
            ascent: 8.0,
            descent: -2.0,
            line_height: 10.0,
        };
        let pts = vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0)];
        let placed = layout_on_path(&run, &pts, 0.0);
        assert_eq!(placed.len(), 2);
    }
}
