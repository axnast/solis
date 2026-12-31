//! Cubic Bézier utilities: evaluation, flattening, bounding boxes, splitting.

use crate::Point;

pub fn eval_cubic(p0: Point, p1: Point, p2: Point, p3: Point, t: f32) -> Point {
    let u = 1.0 - t;
    let b0 = u * u * u;
    let b1 = 3.0 * u * u * t;
    let b2 = 3.0 * u * t * t;
    let b3 = t * t * t;
    Point::new(
        b0 * p0.x + b1 * p1.x + b2 * p2.x + b3 * p3.x,
        b0 * p0.y + b1 * p1.y + b2 * p2.y + b3 * p3.y,
    )
}

pub fn eval_quad(p0: Point, p1: Point, p2: Point, t: f32) -> Point {
    let u = 1.0 - t;
    Point::new(
        u * u * p0.x + 2.0 * u * t * p1.x + t * t * p2.x,
        u * u * p0.y + 2.0 * u * t * p1.y + t * t * p2.y,
    )
}

/// Flatten a cubic into line segments with adaptive subdivision (tolerance in px).
pub fn flatten_cubic(
    p0: Point,
    p1: Point,
    p2: Point,
    p3: Point,
    tolerance: f32,
    out: &mut Vec<Point>,
    depth: u32,
) {
    if depth >= 16 {
        out.push(p3);
        return;
    }
    // Flatness metric: max distance of control points from the chord.
    let chord = p3.sub(p0);
    let len2 = chord.dot(chord);
    let dist = |p: Point| -> f32 {
        if len2 < 1e-9 {
            p.dist(p0)
        } else {
            let t = p.sub(p0).dot(chord) / len2;
            let proj = p0.add(chord.scale(t));
            p.dist(proj)
        }
    };
    if dist(p1).max(dist(p2)) <= tolerance {
        out.push(p3);
        return;
    }
    // de Casteljau split at 0.5
    let p01 = p0.lerp(p1, 0.5);
    let p12 = p1.lerp(p2, 0.5);
    let p23 = p2.lerp(p3, 0.5);
    let p012 = p01.lerp(p12, 0.5);
    let p123 = p12.lerp(p23, 0.5);
    let mid = p012.lerp(p123, 0.5);
    flatten_cubic(p0, p01, p012, mid, tolerance, out, depth + 1);
    flatten_cubic(mid, p123, p23, p3, tolerance, out, depth + 1);
}

/// Tight bounding box of a cubic (uses derivative roots).
pub fn cubic_bounds(p0: Point, p1: Point, p2: Point, p3: Point) -> (Point, Point) {
    let mut min = Point::new(p0.x.min(p3.x), p0.y.min(p3.y));
    let mut max = Point::new(p0.x.max(p3.x), p0.y.max(p3.y));
    for axis in 0..2 {
        let (a, b, c, d) = match axis {
            0 => (p0.x, p1.x, p2.x, p3.x),
            _ => (p0.y, p1.y, p2.y, p3.y),
        };
        // derivative: 3(-a+3b-3c+d)t^2 + 6(a-2b+c)t + 3(b-a)
        let aa = -a + 3.0 * b - 3.0 * c + d;
        let bb = 2.0 * (a - 2.0 * b + c);
        let cc = b - a;
        let mut roots = [0.0f32; 2];
        let mut n = 0;
        if aa.abs() < 1e-9 {
            if bb.abs() > 1e-9 {
                roots[0] = -cc / bb;
                n = 1;
            }
        } else {
            let disc = bb * bb - 4.0 * aa * cc;
            if disc >= 0.0 {
                let sq = disc.sqrt();
                roots[0] = (-bb + sq) / (2.0 * aa);
                roots[1] = (-bb - sq) / (2.0 * aa);
                n = 2;
            }
        }
        for t in roots.iter().take(n) {
            if *t > 0.0 && *t < 1.0 {
                let v = eval_cubic(p0, p1, p2, p3, *t);
                let val = if axis == 0 { v.x } else { v.y };
                if axis == 0 {
                    min.x = min.x.min(val);
                    max.x = max.x.max(val);
                } else {
                    min.y = min.y.min(val);
                    max.y = max.y.max(val);
                }
            }
        }
    }
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoints_match() {
        let (a, b, c, d) = (
            Point::new(0.0, 0.0),
            Point::new(0.0, 100.0),
            Point::new(100.0, 100.0),
            Point::new(100.0, 0.0),
        );
        let mut pts = vec![a];
        flatten_cubic(a, b, c, d, 0.5, &mut pts, 0);
        assert!(pts.len() > 4);
        assert!((pts.last().unwrap().x - 100.0).abs() < 1e-4);
    }
    #[test]
    fn bounds_cover_curve() {
        let (a, b, c, d) = (
            Point::new(0.0, 0.0),
            Point::new(0.0, 100.0),
            Point::new(100.0, 100.0),
            Point::new(100.0, 0.0),
        );
        let (min, max) = cubic_bounds(a, b, c, d);
        assert!(max.y >= 74.0 && max.y <= 76.0, "max.y={}", max.y);
        assert!(min.y >= 0.0);
    }
}
