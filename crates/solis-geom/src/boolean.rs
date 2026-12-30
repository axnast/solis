//! Boolean path operations (union, intersect, difference, xor) via `i_overlay`.

use crate::path::Path;
use i_overlay::core::fill_rule::FillRule as IOFill;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Intersect,
    Difference,
    Xor,
}

fn to_contours(path: &Path) -> Vec<Vec<[f32; 2]>> {
    path.flatten(0.1)
        .into_iter()
        .map(|poly| poly.into_iter().map(|p| [p.x, p.y]).collect())
        .collect()
}

/// Perform a boolean operation between two paths. Returns a new path composed of
/// straight-line segments (curve fidelity is limited by the 0.1px flattening tolerance).
pub fn boolean_op(a: &Path, b: &Path, op: BoolOp) -> Path {
    let subj = to_contours(a);
    let clip = to_contours(b);
    let rule = match op {
        BoolOp::Union => OverlayRule::Union,
        BoolOp::Intersect => OverlayRule::Intersect,
        BoolOp::Difference => OverlayRule::Difference,
        BoolOp::Xor => OverlayRule::Xor,
    };
    let shapes = subj.overlay(&clip, rule, IOFill::NonZero);
    let mut out = Path::new();
    for shape in shapes {
        for contour in shape {
            if contour.len() < 3 {
                continue;
            }
            let mut sp = crate::SubPath::start(crate::Point::new(contour[0][0], contour[0][1]));
            for p in contour.iter().skip(1) {
                sp.line_to(crate::Point::new(p[0], p[1]));
            }
            sp.close();
            out.subpaths.push(sp);
        }
    }
    // i_overlay returns holes as separate contours with opposite orientation under the
    // even-odd rule; switch fill rule so holes are preserved when filled.
    out.fill_rule = crate::FillRule::EvenOdd;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Point, Rect};

    #[test]
    fn union_area_adds() {
        let a = Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        let b = Path::rect(Rect::new(5.0, 0.0, 10.0, 10.0));
        let u = boolean_op(&a, &b, BoolOp::Union);
        let area = u.area();
        assert!((area - 150.0).abs() < 1.0, "area={area}");
    }

    #[test]
    fn intersect_area() {
        let a = Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        let b = Path::rect(Rect::new(5.0, 0.0, 10.0, 10.0));
        let i = boolean_op(&a, &b, BoolOp::Intersect);
        assert!((i.area() - 50.0).abs() < 1.0, "area={}", i.area());
    }

    #[test]
    fn difference_removes_clip() {
        let a = Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        let b = Path::rect(Rect::new(2.0, 2.0, 4.0, 4.0));
        let d = boolean_op(&a, &b, BoolOp::Difference);
        // Outer contour area minus the hole (area() sums absolute contour areas).
        assert!(d.contains(Point::new(1.0, 1.0)));
        assert!(!d.contains(Point::new(4.0, 4.0)));
        let outer = d.flatten(0.1);
        assert_eq!(outer.len(), 2, "expected outer contour plus hole");
        let signed: f32 = outer.iter().map(|p| crate::path::polygon_area(p)).sum();
        assert!((signed.abs() - 84.0).abs() < 1.0, "signed area={signed}");
    }
}
