//! Vector painting onto raster surfaces: anti-aliased path fills, strokes and gradients.
//!
//! Every Solis application that draws vector content (image editor shapes, vector
//! editor, desktop publisher, motion graphics) goes through this single scanline
//! rasterizer so results are consistent and allocation-bounded.

use crate::surface::Surface;
use solis_color::Rgba8;
use solis_geom::stroke::{LineCap, LineJoin, StrokeStyle};
use solis_geom::{FillRule, Path, Point, Rect};

/// Scanline coverage rasterizer. 4 sub-scanlines per pixel row with analytic
/// horizontal coverage gives smooth edges without a per-pixel supersample buffer.
pub fn path_coverage(path: &Path, width: u32, height: u32, antialias: bool) -> Vec<u8> {
    let mut cov = vec![0u8; (width as usize) * (height as usize)];
    rasterize(path, width, height, antialias, |x, y, a| {
        let i = y as usize * width as usize + x as usize;
        let v = cov[i] as u32 + (a * 255.0 + 0.5) as u32;
        cov[i] = v.min(255) as u8;
    });
    cov
}

/// Add anti-aliased path coverage into an f32 accumulation buffer.
pub fn rasterize(
    path: &Path,
    width: u32,
    height: u32,
    antialias: bool,
    mut add: impl FnMut(u32, u32, f32),
) {
    if width == 0 || height == 0 || path.subpaths.is_empty() {
        return;
    }
    let polys = path.flatten(0.25);
    let bounds = path.bounds();
    let y0 = bounds.y.floor().max(0.0) as i64;
    let y1 = (bounds.max_y().ceil() as i64).min(height as i64);
    if y1 <= y0 {
        return;
    }
    let sub = if antialias { 4u32 } else { 1u32 };
    let evenodd = matches!(path.fill_rule, FillRule::EvenOdd);
    let mut xs: Vec<(f32, i32)> = Vec::new();
    for py in y0..y1 {
        // Accumulate horizontal coverage for sub-scanlines of this row.
        let row_start = py as usize * width as usize;
        let mut row = if antialias {
            vec![0f32; width as usize]
        } else {
            Vec::new()
        };
        for s in 0..sub {
            let sy = py as f32 + (s as f32 + 0.5) / sub as f32;
            xs.clear();
            for poly in &polys {
                if poly.len() < 3 {
                    continue;
                }
                for i in 0..poly.len() {
                    let a = poly[i];
                    let b = poly[(i + 1) % poly.len()];
                    if (a.y <= sy) != (b.y <= sy) {
                        let t = (sy - a.y) / (b.y - a.y);
                        let x = a.x + (b.x - a.x) * t;
                        xs.push((x, if b.y > a.y { 1 } else { -1 }));
                    }
                }
            }
            if xs.len() < 2 {
                continue;
            }
            xs.sort_by(|p, q| p.0.total_cmp(&q.0));
            let mut winding = 0;
            for i in 0..xs.len() - 1 {
                winding += xs[i].1;
                let inside = if evenodd {
                    // Even-odd: count crossings instead of winding.
                    let crossings = i as i32 + 1;
                    crossings % 2 == 1
                } else {
                    winding != 0
                };
                if !inside {
                    continue;
                }
                let xa = xs[i].0.max(0.0);
                let xb = xs[i + 1].0.min(width as f32);
                if xb <= xa {
                    continue;
                }
                let w = 1.0 / sub as f32;
                if antialias {
                    add_span_f32(&mut row, xa, xb, w);
                } else {
                    let ia = xa.floor() as i64;
                    let ib = xb.ceil() as i64;
                    for x in ia.max(0)..ib.min(width as i64) {
                        add(x as u32, py as u32, w);
                    }
                }
            }
        }
        if antialias {
            for (x, v) in row.iter().enumerate() {
                if *v > 0.0 {
                    add(x as u32, py as u32, *v);
                }
            }
        }
        let _ = row_start;
    }
}

fn add_span_f32(row: &mut [f32], xa: f32, xb: f32, weight: f32) {
    let ia = xa.floor() as i64;
    let ib = xb.ceil() as i64;
    for x in ia..ib {
        if x < 0 || (x as usize) >= row.len() {
            continue;
        }
        let l = (x as f32).max(xa);
        let r = ((x + 1) as f32).min(xb);
        if r > l {
            row[x as usize] += (r - l) * weight;
        }
    }
}

/// Fill a path with a solid color (source-over, respecting global opacity).
pub fn fill_path(surface: &mut Surface, path: &Path, color: Rgba8, opacity: f32) {
    let cov = path_coverage(path, surface.width, surface.height, true);
    surface.fill_mask(&cov, color, opacity);
}

/// A paint source sampled per pixel in document coordinates.
pub enum Paint<'a> {
    Solid(Rgba8),
    Linear {
        from: Point,
        to: Point,
        stops: &'a [(f32, Rgba8)],
    },
    Radial {
        center: Point,
        radius: f32,
        stops: &'a [(f32, Rgba8)],
    },
}

impl Paint<'_> {
    fn sample(&self, x: f32, y: f32) -> Rgba8 {
        match self {
            Paint::Solid(c) => *c,
            Paint::Linear { from, to, stops } => {
                let d = to.sub(*from);
                let len2 = d.dot(d).max(1e-6);
                let t = (Point::new(x, y).sub(*from).dot(d)) / len2;
                sample_stops(stops, t.clamp(0.0, 1.0))
            }
            Paint::Radial {
                center,
                radius,
                stops,
            } => {
                let dist = Point::new(x, y).dist(*center) / radius.max(1e-6);
                sample_stops(stops, dist.clamp(0.0, 1.0))
            }
        }
    }
}

/// Sample a colour ramp with linear interpolation between stops.
pub fn sample_stops(stops: &[(f32, Rgba8)], t: f32) -> Rgba8 {
    if stops.is_empty() {
        return Rgba8::TRANSPARENT;
    }
    if t <= stops[0].0 {
        return stops[0].1;
    }
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let f = if (t1 - t0).abs() < 1e-6 {
                0.0
            } else {
                (t - t0) / (t1 - t0)
            };
            return c0.lerp(c1, f.clamp(0.0, 1.0));
        }
    }
    stops[stops.len() - 1].1
}

/// Fill a path with a gradient paint.
pub fn fill_path_paint(surface: &mut Surface, path: &Path, paint: &Paint, opacity: f32) {
    let cov = path_coverage(path, surface.width, surface.height, true);
    let bounds = path.bounds();
    let x0 = bounds.x.floor().max(0.0) as u32;
    let y0 = bounds.y.floor().max(0.0) as u32;
    let x1 = (bounds.max_x().ceil() as i64).clamp(0, surface.width as i64) as u32;
    let y1 = (bounds.max_y().ceil() as i64).clamp(0, surface.height as i64) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let m = cov[y as usize * surface.width as usize + x as usize];
            if m == 0 {
                continue;
            }
            let c = paint.sample(x as f32 + 0.5, y as f32 + 0.5);
            let a = (m as f32 / 255.0) * opacity * (c.a as f32 / 255.0);
            if a <= 0.002 {
                continue;
            }
            let dst = surface.get(x, y);
            let out =
                solis_color::composite(solis_color::BlendMode::Normal, dst.to_f32(), c.to_f32(), a);
            surface.set(x, y, Rgba8::from_f32(out[0], out[1], out[2], out[3]));
        }
    }
}

/// Stroke a path with a solid color.
pub fn stroke_path(
    surface: &mut Surface,
    path: &Path,
    color: Rgba8,
    style: StrokeStyle,
    opacity: f32,
) {
    let polys = path.flatten(0.25);
    let mut out = Path::new();
    for poly in &polys {
        let closed = poly.len() > 2;
        let stroked = solis_geom::stroke::stroke_polyline(poly, style, closed);
        out.subpaths.extend(stroked.subpaths);
    }
    fill_path(surface, &out, color, opacity);
}

/// Draw a straight dashed or solid line (used by guides and rulers).
pub fn line(surface: &mut Surface, a: Point, b: Point, color: Rgba8, width_px: f32) {
    let mut path = Path::new();
    let mut sp = solis_geom::SubPath::start(a);
    sp.line_to(b);
    path.subpaths.push(sp);
    stroke_path(
        surface,
        &path,
        color,
        StrokeStyle {
            width: width_px,
            join: LineJoin::Round,
            cap: LineCap::Round,
            miter_limit: 4.0,
        },
        1.0,
    );
}

/// Convert a coverage mask to a `Selection`-compatible mask (already 8-bit coverage).
pub fn coverage_to_mask(cov: Vec<u8>, width: u32, height: u32) -> crate::selection::Selection {
    crate::selection::Selection {
        width,
        height,
        mask: cov,
    }
}

/// Rasterize a path into a standalone transparent surface (for shape layers).
pub fn path_to_surface(path: &Path, width: u32, height: u32, color: Rgba8) -> Surface {
    let mut s = Surface::new(width, height);
    fill_path(&mut s, path, color, 1.0);
    s
}

/// Bounding rect of a path snapped outwards to integers.
pub fn path_pixel_bounds(path: &Path) -> Rect {
    let b = path.bounds();
    Rect::new(
        b.x.floor(),
        b.y.floor(),
        b.max_x().ceil() - b.x.floor(),
        b.max_y().ceil() - b.y.floor(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Path {
        Path::rect(Rect::new(2.0, 2.0, 4.0, 4.0))
    }

    #[test]
    fn fills_interior_only() {
        let mut s = Surface::new(10, 10);
        fill_path(&mut s, &square(), Rgba8::new(255, 0, 0, 255), 1.0);
        assert_eq!(s.get(4, 4).r, 255);
        assert_eq!(s.get(0, 0).a, 0);
        assert_eq!(s.get(9, 9).a, 0);
    }

    #[test]
    fn edges_are_antialiased() {
        let mut s = Surface::new(10, 10);
        let p = Path::rect(Rect::new(2.5, 2.0, 4.0, 4.0));
        fill_path(&mut s, &p, Rgba8::new(255, 255, 255, 255), 1.0);
        let edge = s.get(2, 4).a;
        assert!(edge > 0 && edge < 255, "edge alpha {edge}");
    }

    #[test]
    fn even_odd_hole_is_empty() {
        let mut outer = Path::rect(Rect::new(1.0, 1.0, 8.0, 8.0));
        outer
            .subpaths
            .extend(Path::rect(Rect::new(3.0, 3.0, 4.0, 4.0)).subpaths);
        outer.fill_rule = FillRule::EvenOdd;
        let mut s = Surface::new(10, 10);
        fill_path(&mut s, &outer, Rgba8::WHITE, 1.0);
        assert_eq!(s.get(5, 5).a, 0);
        assert_eq!(s.get(2, 2).a, 255);
    }

    #[test]
    fn linear_gradient_interpolates() {
        let stops = [
            (0.0, Rgba8::new(0, 0, 0, 255)),
            (1.0, Rgba8::new(255, 255, 255, 255)),
        ];
        let paint = Paint::Linear {
            from: Point::new(0.0, 0.0),
            to: Point::new(10.0, 0.0),
            stops: &stops,
        };
        let c = paint.sample(5.0, 0.0);
        assert!(c.r > 120 && c.r < 135);
    }

    #[test]
    fn stroke_draws_outline() {
        let mut s = Surface::new(20, 20);
        let mut p = Path::new();
        let mut sp = solis_geom::SubPath::start(Point::new(4.0, 10.0));
        sp.line_to(Point::new(16.0, 10.0));
        p.subpaths.push(sp);
        let style = StrokeStyle {
            width: 3.0,
            join: LineJoin::Round,
            cap: LineCap::Butt,
            miter_limit: 4.0,
        };
        stroke_path(&mut s, &p, Rgba8::WHITE, style, 1.0);
        assert_eq!(s.get(10, 10).a, 255);
        assert_eq!(s.get(10, 2).a, 0);
    }
}
