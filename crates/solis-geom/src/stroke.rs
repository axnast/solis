//! Stroke outline generation (joins, caps, dashing) producing fillable paths.

use crate::path::{Path, PathVerb};
use crate::{Point, SubPath};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineJoin {
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineCap {
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy)]
pub struct StrokeStyle {
    pub width: f32,
    pub join: LineJoin,
    pub cap: LineCap,
    pub miter_limit: f32,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            width: 1.0,
            join: LineJoin::Miter,
            cap: LineCap::Butt,
            miter_limit: 4.0,
        }
    }
}

/// Compute dash intervals for a polyline of the given length.
pub fn dash_segments(length: f32, pattern: &[f32]) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    if pattern.is_empty() || pattern.iter().all(|v| *v <= 0.0) {
        return vec![(0.0, length)];
    }
    let mut pos = 0.0;
    let mut idx = 0usize;
    let mut on = true;
    while pos < length && out.len() < 100_000 {
        let seg = pattern[idx % pattern.len()].max(0.0);
        let end = (pos + seg).min(length);
        if on && end > pos {
            out.push((pos, end));
        }
        pos = end;
        idx += 1;
        on = !on;
        if seg <= 0.0 && idx > pattern.len() * 4 {
            break;
        }
    }
    out
}

/// Build an outline polygon for a polyline stroke (approximate, adequate for
/// vector rendering and clipping tests).
pub fn stroke_polyline(points: &[Point], style: StrokeStyle, closed: bool) -> Path {
    let hw = style.width.max(0.01) / 2.0;
    let mut out = Path::new();
    if points.len() < 2 {
        if points.len() == 1 && style.cap == LineCap::Round {
            out.subpaths.push(
                Path::ellipse(points[0], hw, hw)
                    .subpaths
                    .into_iter()
                    .next()
                    .unwrap(),
            );
        }
        return out;
    }
    let mut left = Vec::with_capacity(points.len());
    let mut right = Vec::with_capacity(points.len());
    let n = points.len();
    for i in 0..n {
        let prev = if i == 0 {
            if closed {
                points[n - 1]
            } else {
                points[0]
            }
        } else {
            points[i - 1]
        };
        let cur = points[i];
        let next = if i + 1 >= n {
            if closed {
                points[0]
            } else {
                points[n - 1]
            }
        } else {
            points[i + 1]
        };
        let d1 = cur.sub(prev).normalized();
        let d2 = next.sub(cur).normalized();
        let n1 = d1.perp();
        let n2 = d2.perp();
        let mut nrm = n1.add(n2);
        if nrm.len() < 1e-6 {
            nrm = n1;
        }
        nrm = nrm.normalized();
        let cos_half = nrm.dot(n1).max(0.05);
        let miter = (hw / cos_half).min(hw * style.miter_limit.max(1.0));
        let offset = match style.join {
            LineJoin::Miter => nrm.scale(miter),
            LineJoin::Round => nrm.scale(hw),
            LineJoin::Bevel => nrm.scale(hw),
        };
        left.push(cur.add(offset));
        right.push(cur.sub(offset));
    }
    let mut sp = SubPath::start(left[0]);
    for p in left.iter().skip(1) {
        sp.line_to(*p);
    }
    if !closed {
        match style.cap {
            LineCap::Square => {
                let d = points[n - 1].sub(points[n - 2]).normalized();
                sp.line_to(left[n - 1].add(d.scale(hw)));
                sp.line_to(right[n - 1].add(d.scale(hw)));
            }
            LineCap::Round | LineCap::Butt => {
                sp.line_to(right[n - 1]);
            }
        }
    }
    for p in right.iter().rev().skip(if closed { 0 } else { 1 }) {
        sp.line_to(*p);
    }
    if !closed {
        match style.cap {
            LineCap::Square => {
                let d = points[1].sub(points[0]).normalized();
                sp.line_to(right[0].sub(d.scale(hw)));
                sp.line_to(left[0].sub(d.scale(hw)));
            }
            _ => {
                sp.line_to(left[0]);
            }
        }
    }
    sp.close();
    out.subpaths.push(sp);
    out
}

/// Collapse degenerate verbs for cleaner serialization.
pub fn simplify(path: &mut Path) {
    for sp in &mut path.subpaths {
        sp.verbs
            .retain(|v: &PathVerb| v.p0().dist(v.p3()) > 1e-5 || !v.is_line());
    }
    path.subpaths.retain(|sp| !sp.verbs.is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dash_alternates() {
        let d = dash_segments(10.0, &[3.0, 2.0]);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0], (0.0, 3.0));
        assert_eq!(d[1], (5.0, 8.0));
    }
    #[test]
    fn stroke_area_positive() {
        let pts = vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)];
        let p = stroke_polyline(
            &pts,
            StrokeStyle {
                width: 2.0,
                ..Default::default()
            },
            false,
        );
        assert!(p.area() > 15.0);
    }
}
