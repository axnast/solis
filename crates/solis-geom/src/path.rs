//! Path model with cubic segments, fill rules, bounds and hit testing.

use crate::{Affine, Point, Rect};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PathVerb {
    /// Starting point of the segment.
    pub start: (f32, f32),
    /// Control point 1.
    pub c1: (f32, f32),
    /// Control point 2.
    pub c2: (f32, f32),
    /// Segment end point.
    pub end: (f32, f32),
}

impl PathVerb {
    pub fn line(a: Point, b: Point) -> Self {
        // A cubic with controls at 1/3 and 2/3 is exactly a line.
        let c1 = a.lerp(b, 1.0 / 3.0);
        let c2 = a.lerp(b, 2.0 / 3.0);
        Self {
            start: (a.x, a.y),
            c1: (c1.x, c1.y),
            c2: (c2.x, c2.y),
            end: (b.x, b.y),
        }
    }
    pub fn cubic(a: Point, c1: Point, c2: Point, b: Point) -> Self {
        Self {
            start: (a.x, a.y),
            c1: (c1.x, c1.y),
            c2: (c2.x, c2.y),
            end: (b.x, b.y),
        }
    }
    pub fn p0(&self) -> Point {
        Point::new(self.start.0, self.start.1)
    }
    pub fn p1(&self) -> Point {
        Point::new(self.c1.0, self.c1.1)
    }
    pub fn p2(&self) -> Point {
        Point::new(self.c2.0, self.c2.1)
    }
    pub fn p3(&self) -> Point {
        Point::new(self.end.0, self.end.1)
    }
    pub fn is_line(&self) -> bool {
        let (a, b, c, d) = (self.p0(), self.p1(), self.p2(), self.p3());
        let chord = d.sub(a);
        if chord.len() < 1e-6 {
            return false;
        }
        let check = |p: Point| -> bool {
            let t = p.sub(a).dot(chord) / chord.dot(chord);
            let proj = a.add(chord.scale(t));
            p.dist(proj) < 1e-3
        };
        check(b) && check(c)
    }
    pub fn transformed(&self, m: Affine) -> Self {
        let a = m.apply(self.p0());
        let b = m.apply(self.p1());
        let c = m.apply(self.p2());
        let d = m.apply(self.p3());
        Self::cubic(a, b, c, d)
    }
}

/// One subpath: an explicit start point plus a run of segments, optionally closed.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SubPath {
    /// The originating move-to point.
    pub origin: Point,
    pub verbs: Vec<PathVerb>,
    pub closed: bool,
}

impl SubPath {
    pub fn start(p: Point) -> Self {
        Self {
            origin: p,
            verbs: vec![],
            closed: false,
        }
    }
    pub fn current(&self) -> Point {
        self.verbs.last().map(|v| v.p3()).unwrap_or(self.origin)
    }
    pub fn line_to(&mut self, p: Point) -> &mut Self {
        let start = self.current();
        self.verbs.push(PathVerb::line(start, p));
        self
    }
    pub fn cubic_to(&mut self, c1: Point, c2: Point, p: Point) -> &mut Self {
        let start = self.current();
        self.verbs.push(PathVerb::cubic(start, c1, c2, p));
        self
    }
    pub fn close(&mut self) -> &mut Self {
        self.closed = true;
        self
    }
    /// All structural points including the origin.
    pub fn all_points(&self) -> Vec<Point> {
        let mut v = vec![self.origin];
        for verb in &self.verbs {
            v.push(verb.p3());
        }
        v
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

/// A path made of subpaths. All coordinates are in document units.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Path {
    pub subpaths: Vec<SubPath>,
    pub fill_rule: FillRule,
}

impl Path {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn rect(r: Rect) -> Self {
        let mut sp = SubPath::start(Point::new(r.x, r.y));
        sp.line_to(Point::new(r.max_x(), r.y));
        sp.line_to(Point::new(r.max_x(), r.max_y()));
        sp.line_to(Point::new(r.x, r.max_y()));
        sp.close();
        Self {
            subpaths: vec![sp],
            fill_rule: FillRule::NonZero,
        }
    }

    pub fn ellipse(center: Point, rx: f32, ry: f32) -> Self {
        // Kappa for a 90° circular arc approximation.
        let k = 0.552_284_8;
        let (cx, cy) = (center.x, center.y);
        let mut sp = SubPath {
            origin: Point::new(cx, cy - ry),
            verbs: vec![
                PathVerb::cubic(
                    Point::new(cx, cy - ry),
                    Point::new(cx + rx * k, cy - ry),
                    Point::new(cx + rx, cy - ry * k),
                    Point::new(cx + rx, cy),
                ),
                PathVerb::cubic(
                    Point::new(cx + rx, cy),
                    Point::new(cx + rx, cy + ry * k),
                    Point::new(cx + rx * k, cy + ry),
                    Point::new(cx, cy + ry),
                ),
                PathVerb::cubic(
                    Point::new(cx, cy + ry),
                    Point::new(cx - rx * k, cy + ry),
                    Point::new(cx - rx, cy + ry * k),
                    Point::new(cx - rx, cy),
                ),
                PathVerb::cubic(
                    Point::new(cx - rx, cy),
                    Point::new(cx - rx, cy - ry * k),
                    Point::new(cx - rx * k, cy - ry),
                    Point::new(cx, cy - ry),
                ),
            ],
            closed: true,
        };
        sp.close();
        Self {
            subpaths: vec![sp],
            fill_rule: FillRule::NonZero,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.subpaths.iter().all(|s| s.verbs.is_empty())
    }

    pub fn transformed(&self, m: Affine) -> Path {
        Path {
            subpaths: self
                .subpaths
                .iter()
                .map(|sp| SubPath {
                    origin: m.apply(sp.origin),
                    verbs: sp.verbs.iter().map(|v| v.transformed(m)).collect(),
                    closed: sp.closed,
                })
                .collect(),
            fill_rule: self.fill_rule,
        }
    }

    /// Flatten all subpaths to polylines (each polygon closes if `closed`).
    pub fn flatten(&self, tolerance: f32) -> Vec<Vec<Point>> {
        let mut out = Vec::with_capacity(self.subpaths.len());
        for sp in &self.subpaths {
            let mut poly = Vec::with_capacity(sp.verbs.len() * 8 + 2);
            poly.push(sp.origin);
            for v in &sp.verbs {
                crate::bezier::flatten_cubic(
                    v.p0(),
                    v.p1(),
                    v.p2(),
                    v.p3(),
                    tolerance,
                    &mut poly,
                    0,
                );
            }
            if sp.closed {
                if let (Some(f), Some(l)) = (poly.first().copied(), poly.last().copied()) {
                    if f.dist(l) > 1e-4 {
                        poly.push(f);
                    }
                }
            }
            if poly.len() >= 2 {
                out.push(poly);
            }
        }
        out
    }

    pub fn bounds(&self) -> Rect {
        let mut min = Point::new(f32::INFINITY, f32::INFINITY);
        let mut max = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut any = false;
        for sp in &self.subpaths {
            min = Point::new(min.x.min(sp.origin.x), min.y.min(sp.origin.y));
            max = Point::new(max.x.max(sp.origin.x), max.y.max(sp.origin.y));
            any = true;
            for v in &sp.verbs {
                let (lo, hi) = crate::bezier::cubic_bounds(v.p0(), v.p1(), v.p2(), v.p3());
                min = Point::new(min.x.min(lo.x), min.y.min(lo.y));
                max = Point::new(max.x.max(hi.x), max.y.max(hi.y));
            }
        }
        if !any {
            return Rect::default();
        }
        Rect::from_points(min, max)
    }

    /// Fill-rule aware point containment test on the flattened polygon set.
    ///
    /// Even-odd: parity across every contour. Non-zero: winding sum across contours.
    pub fn contains(&self, p: Point) -> bool {
        let polys = self.flatten(0.15);
        let mut wind = 0i32;
        let mut parity = false;
        for poly in &polys {
            wind += winding_number(p, poly);
            if point_in_polygon_evenodd(p, poly) {
                parity = !parity;
            }
        }
        match self.fill_rule {
            FillRule::EvenOdd => parity,
            FillRule::NonZero => wind != 0,
        }
    }

    /// Approximate area (shoelace on flattened outlines).
    pub fn area(&self) -> f32 {
        self.flatten(0.1)
            .iter()
            .map(|poly| polygon_area(poly).abs())
            .sum()
    }
}

pub fn point_in_polygon_evenodd(p: Point, poly: &[Point]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) {
            let x = a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x);
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

pub fn winding_number(p: Point, poly: &[Point]) -> i32 {
    let mut wn = 0;
    let n = poly.len();
    if n < 3 {
        return 0;
    }
    let is_left = |a: Point, b: Point, p: Point| -> f32 {
        (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y)
    };
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        if a.y <= p.y {
            if b.y > p.y && is_left(a, b, p) > 0.0 {
                wn += 1;
            }
        } else if b.y <= p.y && is_left(a, b, p) < 0.0 {
            wn -= 1;
        }
    }
    wn
}

pub fn polygon_area(poly: &[Point]) -> f32 {
    let n = poly.len();
    if n < 3 {
        return 0.0;
    }
    let mut s = 0.0;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        s += a.x * b.y - b.x * a.y;
    }
    s / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rect_contains() {
        let p = Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        assert!(p.contains(Point::new(5.0, 5.0)));
        assert!(!p.contains(Point::new(15.0, 5.0)));
    }
    #[test]
    fn ellipse_area_close() {
        let p = Path::ellipse(Point::new(0.0, 0.0), 10.0, 10.0);
        let area = p.area();
        let expect = std::f32::consts::PI * 100.0;
        assert!((area - expect).abs() / expect < 0.02, "area={area}");
    }
    #[test]
    fn bounds_match() {
        let p = Path::rect(Rect::new(2.0, 3.0, 4.0, 5.0));
        let b = p.bounds();
        assert!((b.x - 2.0).abs() < 1e-3 && (b.w - 4.0).abs() < 1e-3);
    }
}
