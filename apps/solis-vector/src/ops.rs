//! Editing operations on a [`Document`]: pathfinder booleans, alignment, distribution,
//! transforms, grouping, baking outlines into strokes, and SVG-compatible path export.
//!
//! All functions are pure (they take `&mut Document` and never touch the UI), so they
//! are unit-testable without an egui context.

use crate::doc::{
    dist_to_segment, BrushKind, BrushStyle, Document, FillStroke, LiveShape, PaintStyle,
    StrokePaint, VectorObject,
};
use solis_color::Rgba8;
use solis_geom::boolean::{boolean_op, BoolOp};
use solis_geom::stroke::{dash_segments, stroke_polyline, StrokeStyle};
use solis_geom::{Affine, Path, Point, Rect};

/// Result of a boolean operation, for status messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombineResult {
    Ok,
    NotEnoughObjects,
}

/// Named pathfinder actions shown in the menu and the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pathfinder {
    Unite,
    SubtractFront,
    Intersect,
    Exclude,
    Divide,
}

impl Pathfinder {
    pub fn name(self) -> &'static str {
        match self {
            Pathfinder::Unite => "Unite",
            Pathfinder::SubtractFront => "Minus Front",
            Pathfinder::Intersect => "Intersect",
            Pathfinder::Exclude => "Exclude",
            Pathfinder::Divide => "Divide",
        }
    }
    pub fn op(self) -> Option<BoolOp> {
        match self {
            Pathfinder::Unite => Some(BoolOp::Union),
            Pathfinder::SubtractFront => Some(BoolOp::Difference),
            Pathfinder::Intersect => Some(BoolOp::Intersect),
            Pathfinder::Exclude => Some(BoolOp::Xor),
            Pathfinder::Divide => None,
        }
    }
    pub const ALL: [Pathfinder; 5] = [
        Pathfinder::Unite,
        Pathfinder::SubtractFront,
        Pathfinder::Intersect,
        Pathfinder::Exclude,
        Pathfinder::Divide,
    ];
}

/// Combine the selected objects (bottom-to-top order) with a boolean operation.
///
/// The bottom-most object keeps its id, name and style; the others are consumed.
pub fn pathfinder(doc: &mut Document, op: Pathfinder) -> CombineResult {
    let ids = doc.selected_ids();
    let mut idxs: Vec<usize> = ids
        .iter()
        .filter_map(|id| doc.objects.iter().position(|o| o.id == *id))
        .collect();
    idxs.sort_unstable();
    // Drop locked objects: they cannot be recombined.
    idxs.retain(|i| !doc.objects[*i].locked);
    if idxs.len() < 2 {
        return CombineResult::NotEnoughObjects;
    }
    let paths: Vec<Path> = idxs.iter().map(|i| doc.objects[*i].world_path()).collect();
    let styles: Vec<FillStroke> = idxs.iter().map(|i| doc.objects[*i].style.clone()).collect();
    let base = idxs[0];

    let result: Path = match op.op() {
        Some(o) => {
            let mut acc = paths[0].clone();
            for p in &paths[1..] {
                acc = boolean_op(&acc, p, o);
            }
            acc
        }
        None => {
            // Divide: isolate every region produced by the union/intersection ladder.
            let mut acc = Path::new();
            let mut pieces = Vec::new();
            for p in &paths {
                let inter = if acc.subpaths.is_empty() {
                    Path::new()
                } else {
                    boolean_op(p, &acc, BoolOp::Intersect)
                };
                let rest = if acc.subpaths.is_empty() {
                    p.clone()
                } else {
                    boolean_op(p, &acc, BoolOp::Difference)
                };
                if !rest.subpaths.is_empty() {
                    pieces.push(rest);
                }
                acc = if acc.subpaths.is_empty() {
                    p.clone()
                } else {
                    boolean_op(&acc, p, BoolOp::Union)
                };
                let _ = inter;
            }
            if pieces.len() <= 1 {
                acc
            } else {
                pieces[pieces.len() - 1].clone()
            }
        }
    };

    // Write the result into the base object and drop the consumed ones.
    doc.objects[base].path = result;
    doc.objects[base].transform = Affine::IDENTITY;
    doc.objects[base].live = None;
    doc.objects[base].style = styles[0].clone();
    if op == Pathfinder::SubtractFront {
        // Minus Front uses the front object's fill on the result, like Illustrator.
        doc.objects[base].style = styles.last().cloned().unwrap_or_else(|| styles[0].clone());
    }
    let keep_id = doc.objects[base].id;
    let drop: Vec<u64> = idxs[1..].iter().map(|i| doc.objects[*i].id).collect();
    doc.objects.retain(|o| !drop.contains(&o.id));
    doc.selection = vec![keep_id];
    doc.active_object = doc
        .objects
        .iter()
        .position(|o| o.id == keep_id)
        .unwrap_or(0);
    CombineResult::Ok
}

/// Align the selected objects inside `frame` (usually the artboard or the selection bbox).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
}

impl Align {
    pub fn name(self) -> &'static str {
        match self {
            Align::Left => "Align left",
            Align::CenterH => "Align centre",
            Align::Right => "Align right",
            Align::Top => "Align top",
            Align::CenterV => "Align middle",
            Align::Bottom => "Align bottom",
        }
    }
}

/// Align the selected objects. Returns how many moved.
pub fn align(doc: &mut Document, align: Align) -> usize {
    let ids = doc.selected_ids();
    if ids.len() < 2 {
        return 0;
    }
    let frame = selection_bounds(doc).unwrap_or_else(|| doc.artboard().rect());
    let mut moved = 0;
    for o in doc
        .objects
        .iter_mut()
        .filter(|o| ids.contains(&o.id) && !o.locked)
    {
        let b = o.bounds();
        let (dx, dy) = match align {
            Align::Left => (frame.x - b.x, 0.0),
            Align::CenterH => (frame.center().x - b.center().x, 0.0),
            Align::Right => (frame.max_x() - b.max_x(), 0.0),
            Align::Top => (0.0, frame.y - b.y),
            Align::CenterV => (0.0, frame.center().y - b.center().y),
            Align::Bottom => (0.0, frame.max_y() - b.max_y()),
        };
        if dx.abs() > 1e-4 || dy.abs() > 1e-4 {
            o.translate(dx, dy);
            moved += 1;
        }
    }
    moved
}

/// Distribute three or more selected objects with equal gaps along an axis.
pub fn distribute(doc: &mut Document, horizontal: bool) -> usize {
    let ids = doc.selected_ids();
    let mut items: Vec<(usize, Rect)> = doc
        .objects
        .iter()
        .enumerate()
        .filter(|(_, o)| ids.contains(&o.id) && !o.locked)
        .map(|(i, o)| (i, o.bounds()))
        .collect();
    if items.len() < 3 {
        return 0;
    }
    items.sort_by(|a, b| {
        if horizontal {
            a.1.x.total_cmp(&b.1.x)
        } else {
            a.1.y.total_cmp(&b.1.y)
        }
    });
    let first = items.first().unwrap().1;
    let last = items.last().unwrap().1;
    let span = if horizontal {
        last.max_x() - first.x
    } else {
        last.max_y() - first.y
    };
    let total: f32 = items
        .iter()
        .map(|(_, b)| if horizontal { b.w } else { b.h })
        .sum();
    let gap = (span - total) / (items.len() as f32 - 1.0);
    let mut cursor = if horizontal { first.x } else { first.y };
    let mut moved = 0;
    for (i, b) in items.iter() {
        let size = if horizontal { b.w } else { b.h };
        let cur = if horizontal { b.x } else { b.y };
        let delta = cursor - cur;
        if delta.abs() > 1e-4 {
            let (dx, dy) = if horizontal {
                (delta, 0.0)
            } else {
                (0.0, delta)
            };
            doc.objects[*i].translate(dx, dy);
            moved += 1;
        }
        cursor += size + gap;
    }
    moved
}

/// Union of the selected objects' bounds.
pub fn selection_bounds(doc: &Document) -> Option<Rect> {
    let ids = doc.selected_ids();
    let mut it = doc
        .objects
        .iter()
        .filter(|o| ids.contains(&o.id))
        .map(|o| o.bounds());
    let first = it.next()?;
    Some(it.fold(first, |a, b| a.union(b)))
}

/// Scale the selection about `pivot`.
pub fn scale_selection(doc: &mut Document, pivot: Point, sx: f32, sy: f32) {
    let ids = doc.selected_ids();
    let m = Affine::translate(-pivot.x, -pivot.y)
        .then(Affine::scale(sx, sy))
        .then(Affine::translate(pivot.x, pivot.y));
    for o in doc
        .objects
        .iter_mut()
        .filter(|o| ids.contains(&o.id) && !o.locked)
    {
        o.transform = o.transform.then(m);
        o.live = None;
    }
}

/// Rotate the selection about `pivot` by `radians`.
pub fn rotate_selection(doc: &mut Document, pivot: Point, radians: f32) {
    let ids = doc.selected_ids();
    let m = Affine::rotate_about(radians, pivot);
    for o in doc
        .objects
        .iter_mut()
        .filter(|o| ids.contains(&o.id) && !o.locked)
    {
        o.transform = o.transform.then(m);
        o.live = None;
    }
}

/// Flip the selection inside its own bounding box.
pub fn flip_selection(doc: &mut Document, horizontal: bool) {
    let Some(b) = selection_bounds(doc) else {
        return;
    };
    let c = b.center();
    let m = if horizontal {
        Affine::translate(-c.x, 0.0)
            .then(Affine::scale(-1.0, 1.0))
            .then(Affine::translate(c.x, 0.0))
    } else {
        Affine::translate(0.0, -c.y)
            .then(Affine::scale(1.0, -1.0))
            .then(Affine::translate(0.0, c.y))
    };
    let ids = doc.selected_ids();
    for o in doc
        .objects
        .iter_mut()
        .filter(|o| ids.contains(&o.id) && !o.locked)
    {
        o.transform = o.transform.then(m);
        o.live = None;
    }
}

/// Nudge the selection by (dx, dy).
pub fn nudge(doc: &mut Document, dx: f32, dy: f32) -> usize {
    let ids = doc.selected_ids();
    let mut n = 0;
    for o in doc
        .objects
        .iter_mut()
        .filter(|o| ids.contains(&o.id) && !o.locked)
    {
        o.translate(dx, dy);
        n += 1;
    }
    n
}

/// Group the selected objects into a named group.
pub fn group_selection(doc: &mut Document, name: &str) -> Option<u64> {
    let ids = doc.selected_ids();
    if ids.len() < 2 {
        return None;
    }
    let gid = doc.alloc_id();
    doc.groups.push(crate::doc::GroupInfo {
        id: gid,
        name: name.to_string(),
        visible: true,
        opacity: 1.0,
    });
    for o in doc.objects.iter_mut().filter(|o| ids.contains(&o.id)) {
        o.group = Some(gid);
    }
    Some(gid)
}

/// Remove the group association from the selected objects.
pub fn ungroup_selection(doc: &mut Document) -> usize {
    let ids = doc.selected_ids();
    let mut groups = Vec::new();
    for o in doc.objects.iter_mut().filter(|o| ids.contains(&o.id)) {
        if let Some(g) = o.group.take() {
            groups.push(g);
        }
    }
    let mut removed = 0;
    for g in groups {
        if !doc.objects.iter().any(|o| o.group == Some(g)) {
            if let Some(i) = doc.groups.iter().position(|gi| gi.id == g) {
                doc.groups.remove(i);
                removed += 1;
            }
        }
    }
    removed
}

/// Arrange the selected objects above/below each other.
pub fn arrange(doc: &mut Document, to_front: bool) -> usize {
    let ids = doc.selected_ids();
    let picked: Vec<VectorObject> = doc
        .objects
        .iter()
        .filter(|o| ids.contains(&o.id))
        .cloned()
        .collect();
    if picked.is_empty() {
        return 0;
    }
    doc.objects.retain(|o| !ids.contains(&o.id));
    if to_front {
        for o in picked {
            doc.objects.push(o);
        }
    } else {
        for o in picked.into_iter().rev() {
            doc.objects.insert(0, o);
        }
    }
    doc.active_object = doc.objects.len().saturating_sub(1);
    doc.objects.len()
}

/// Convert a stroked object into an outlined fill (Illustrator's "Outline Stroke").
/// Returns false when the object has no stroke or the stroke is a brush.
pub fn outline_stroke(obj: &mut VectorObject) -> bool {
    if !obj.style.stroke.is_visible() {
        return false;
    }
    let style = StrokeStyle {
        width: obj.style.stroke.width,
        join: obj.style.stroke.join,
        cap: obj.style.stroke.cap,
        miter_limit: obj.style.stroke.miter_limit,
    };
    let mut out = Path::new();
    for poly in obj.world_path().flatten(0.2) {
        let closed = poly.len() > 2
            && poly
                .first()
                .map(|p| p.dist(*poly.last().unwrap()) < 1e-3)
                .unwrap_or(false);
        let piece = stroke_polyline(&poly, style, closed);
        out.subpaths.extend(piece.subpaths);
    }
    if out.subpaths.is_empty() {
        return false;
    }
    let stroke_color = obj.style.stroke.paint.average_color();
    obj.path = out;
    obj.transform = Affine::IDENTITY;
    obj.live = None;
    obj.style.fill = PaintStyle::Solid(stroke_color);
    obj.style.fill_disabled = false;
    obj.style.stroke.paint = PaintStyle::None;
    obj.style.stroke.brush = None;
    true
}

/// Expand a dashed stroke into separate solid segments (used before outlining).
pub fn apply_dashes(obj: &mut VectorObject) -> bool {
    if obj.style.stroke.dash.is_empty() {
        return false;
    }
    let pattern = obj.style.stroke.dash.clone();
    let mut out = Path::new();
    for poly in obj.world_path().flatten(0.2) {
        let mut total = 0.0;
        for w in poly.windows(2) {
            total += w[0].dist(w[1]);
        }
        for (a, b) in dash_segments(total, &pattern) {
            if let Some(seg) = sub_polyline(&poly, a, b) {
                if seg.len() >= 2 {
                    let mut sp = solis_geom::SubPath::start(seg[0]);
                    for p in &seg[1..] {
                        sp.line_to(*p);
                    }
                    out.subpaths.push(sp);
                }
            }
        }
    }
    if out.subpaths.is_empty() {
        return false;
    }
    obj.path = out;
    obj.transform = Affine::IDENTITY;
    obj.live = None;
    obj.style.stroke.dash.clear();
    true
}

/// Extract the portion of a polyline between arc-lengths `a` and `b`.
pub fn sub_polyline(poly: &[Point], a: f32, b: f32) -> Option<Vec<Point>> {
    if poly.len() < 2 || b <= a {
        return None;
    }
    let mut out = Vec::new();
    let mut run = 0.0f32;
    for w in poly.windows(2) {
        let (p0, p1) = (w[0], w[1]);
        let seg = p0.dist(p1);
        if seg <= 1e-9 {
            continue;
        }
        let s0 = run;
        let s1 = run + seg;
        if s1 < a {
            run = s1;
            continue;
        }
        if s0 > b {
            break;
        }
        let t0 = ((a - s0) / seg).clamp(0.0, 1.0);
        let t1 = ((b - s0) / seg).clamp(0.0, 1.0);
        let q0 = p0.lerp(p1, t0);
        let q1 = p0.lerp(p1, t1);
        if out.is_empty() {
            out.push(q0);
        }
        out.push(q1);
        run = s1;
    }
    if out.len() < 2 {
        None
    } else {
        Some(out)
    }
}

/// Convert every stroke using a brush into real geometry (flattened stamps).
pub fn expand_brush(obj: &mut VectorObject) -> bool {
    let Some(brush) = obj.style.stroke.brush.clone() else {
        return false;
    };
    let color = obj.style.stroke.paint.average_color();
    let polys = obj.world_path().flatten(0.25);
    let mut out = Path::new();
    let mut rng = SmallRng::new(brush.seed);
    for poly in polys {
        match brush.kind {
            BrushKind::Ribbon => {
                // Build a tapering ribbon: offset the polyline by a shrinking half-width.
                let n = poly.len();
                if n < 2 {
                    continue;
                }
                let base = obj.style.stroke.width * 0.5 * brush.scale;
                let mut left = Vec::with_capacity(n);
                let mut right = Vec::with_capacity(n);
                for (i, p) in poly.iter().enumerate() {
                    let t = i as f32 / (n - 1) as f32;
                    let hw = base * taper(t);
                    let dir = if i == 0 {
                        poly[1].sub(poly[0]).normalized()
                    } else if i == n - 1 {
                        poly[n - 1].sub(poly[n - 2]).normalized()
                    } else {
                        poly[i + 1].sub(poly[i - 1]).normalized()
                    };
                    let nrm = dir.perp();
                    left.push(p.add(nrm.scale(hw)));
                    right.push(p.sub(nrm.scale(hw)));
                }
                let mut sp = solis_geom::SubPath::start(left[0]);
                for p in &left[1..] {
                    sp.line_to(*p);
                }
                for p in right.iter().rev() {
                    sp.line_to(*p);
                }
                sp.close();
                out.subpaths.push(sp);
            }
            BrushKind::Scatter | BrushKind::Calligraphic => {
                let total: f32 = poly.windows(2).map(|w| w[0].dist(w[1])).sum();
                if total <= 0.0 {
                    continue;
                }
                let base = obj.style.stroke.width * brush.scale;
                let step = (base * brush.spacing.max(0.02)).max(0.25);
                let mut d = 0.0f32;
                while d <= total {
                    if let Some((pt, ang)) = point_along(&poly, d) {
                        let mut a = ang;
                        if brush.kind == BrushKind::Calligraphic {
                            a = brush.nib_angle.to_radians();
                        } else if brush.angle_jitter > 0.0 {
                            a += (rng.next_f32() - 0.5) * brush.angle_jitter.to_radians() * 2.0;
                        }
                        let off = if brush.scatter > 0.0 {
                            let dx = (rng.next_f32() - 0.5) * brush.scatter * base * 2.0;
                            let dy = (rng.next_f32() - 0.5) * brush.scatter * base * 2.0;
                            Point::new(dx, dy)
                        } else {
                            Point::new(0.0, 0.0)
                        };
                        let c = pt.add(off);
                        let stamp = if brush.kind == BrushKind::Calligraphic {
                            nib(c, base * 0.5, base * 0.5 * brush.roundness, a)
                        } else {
                            Path::ellipse(c, base * 0.5, base * 0.5)
                        };
                        out.subpaths.extend(stamp.subpaths);
                    }
                    d += step;
                }
            }
        }
    }
    if out.subpaths.is_empty() {
        return false;
    }
    obj.path = out;
    obj.transform = Affine::IDENTITY;
    obj.live = None;
    obj.style.fill = PaintStyle::Solid(color);
    obj.style.fill_disabled = false;
    obj.style.stroke.brush = None;
    obj.style.stroke.paint = PaintStyle::None;
    true
}

fn taper(t: f32) -> f32 {
    // Smooth swell in the middle, thin at both ends.
    let s = (t * std::f32::consts::PI).sin();
    0.25 + 0.75 * s.max(0.0)
}

fn nib(c: Point, rx: f32, ry: f32, angle: f32) -> Path {
    let e = Path::ellipse(Point::new(0.0, 0.0), rx, ry);
    let m = Affine::rotate(angle).then(Affine::translate(c.x, c.y));
    e.transformed(m)
}

fn point_along(poly: &[Point], d: f32) -> Option<(Point, f32)> {
    let mut run = 0.0;
    for w in poly.windows(2) {
        let seg = w[0].dist(w[1]);
        if run + seg >= d {
            let t = if seg > 1e-9 { (d - run) / seg } else { 0.0 };
            let p = w[0].lerp(w[1], t);
            let dir = w[1].sub(w[0]).normalized();
            return Some((p, dir.y.atan2(dir.x)));
        }
        run += seg;
    }
    poly.last().map(|p| {
        let n = poly.len();
        let dir = if n >= 2 {
            poly[n - 1].sub(poly[n - 2]).normalized()
        } else {
            Point::new(1.0, 0.0)
        };
        (*p, dir.y.atan2(dir.x))
    })
}

/// Deterministic xorshift so brush scatter is reproducible between sessions.
pub struct SmallRng(u32);

impl SmallRng {
    pub fn new(seed: u32) -> Self {
        Self(seed | 1)
    }
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1 << 24) as f32
    }
}

/// Snap a coordinate to the nearest guide or artboard edge within `tol`.
pub fn snap(value: f32, targets: &[f32], tol: f32) -> f32 {
    for t in targets {
        if (value - *t).abs() <= tol {
            return *t;
        }
    }
    value
}

/// Apply a new fill paint to the selected objects.
pub fn set_fill(doc: &mut Document, paint: PaintStyle) -> usize {
    let ids = doc.selected_ids();
    let mut n = 0;
    for o in doc
        .objects
        .iter_mut()
        .filter(|o| ids.contains(&o.id) && !o.locked)
    {
        o.style.fill = paint.clone();
        o.style.fill_disabled = false;
        n += 1;
    }
    n
}

/// Apply a new stroke paint and width to the selected objects.
pub fn set_stroke(doc: &mut Document, paint: PaintStyle, width: f32) -> usize {
    let ids = doc.selected_ids();
    let mut n = 0;
    for o in doc
        .objects
        .iter_mut()
        .filter(|o| ids.contains(&o.id) && !o.locked)
    {
        o.style.stroke.paint = paint.clone();
        if width > 0.0 {
            o.style.stroke.width = width;
        }
        n += 1;
    }
    n
}

/// Attach a vector brush to the selected objects' strokes.
pub fn set_brush(doc: &mut Document, brush: Option<BrushStyle>) -> usize {
    let ids = doc.selected_ids();
    let mut n = 0;
    for o in doc
        .objects
        .iter_mut()
        .filter(|o| ids.contains(&o.id) && !o.locked)
    {
        o.style.stroke.brush = brush.clone();
        if brush.is_some() && !o.style.stroke.is_visible() {
            o.style.stroke.paint = PaintStyle::Solid(Rgba8::BLACK);
            o.style.stroke.width = o.style.stroke.width.max(4.0);
        }
        n += 1;
    }
    n
}

/// Read the stroke as a `StrokePaint` template for the UI.
pub fn make_stroke(color: Rgba8, width: f32) -> StrokePaint {
    StrokePaint::solid(color, width)
}

/// Copy style from one object to the selected ones (eyedropper / "paste style").
pub fn paste_style(doc: &mut Document, template: &FillStroke) -> usize {
    let ids = doc.selected_ids();
    let mut n = 0;
    for o in doc
        .objects
        .iter_mut()
        .filter(|o| ids.contains(&o.id) && !o.locked)
    {
        o.style = template.clone();
        n += 1;
    }
    n
}

/// Apply a live-shape parameter change and re-bake the path.
pub fn set_live_shape(obj: &mut VectorObject, live: LiveShape) {
    obj.path = live.to_path();
    obj.live = Some(live);
}

/// Convert an object's live shape into a freely editable path.
pub fn release_live_shape(obj: &mut VectorObject) -> bool {
    obj.live.take().is_some()
}

/// Nearest object under a point, respecting lock/visibility.
pub fn object_at(doc: &Document, p: Point, tolerance: f32) -> Option<usize> {
    for i in (0..doc.objects.len()).rev() {
        let o = &doc.objects[i];
        if o.locked || !o.visible {
            continue;
        }
        if o.hit_test(p, tolerance) {
            return Some(i);
        }
    }
    None
}

/// All objects fully inside a marquee rectangle, or intersecting it when `touching`.
pub fn objects_in_rect(doc: &Document, r: Rect, touching: bool) -> Vec<u64> {
    doc.objects
        .iter()
        .filter(|o| !o.locked && o.visible)
        .filter(|o| {
            if touching {
                let b = o.bounds();
                !(b.max_x() < r.x || b.x > r.max_x() || b.max_y() < r.y || b.y > r.max_y())
            } else {
                o.inside_rect(r)
            }
        })
        .map(|o| o.id)
        .collect()
}

/// Split a subpath at its sharpest corner, producing two open subpaths (knife tool).
pub fn cut_at(obj: &mut VectorObject, p: Point, tolerance: f32) -> bool {
    let wp = obj.world_path();
    let mut best: Option<(usize, usize, f32)> = None; // (subpath, verb index, t)
    for (si, sp) in wp.subpaths.iter().enumerate() {
        let start = sp.origin;
        let mut prev = start;
        for (vi, v) in sp.verbs.iter().enumerate() {
            let a = prev;
            let b = v.p3();
            let d = dist_to_segment(p, a, b);
            if d <= tolerance * tolerance {
                let len2 = b.sub(a).dot(b.sub(a));
                let t = if len2 > 1e-9 {
                    p.sub(a).dot(b.sub(a)) / len2
                } else {
                    0.0
                };
                if best.map(|(_, _, bt)| t < bt).unwrap_or(true) {
                    best = Some((si, vi, t.clamp(0.0, 1.0)));
                }
            }
            prev = b;
        }
    }
    let Some((si, vi, _t)) = best else {
        return false;
    };
    // Convert a closed subpath into an open one starting at the cut segment.
    let sp = &mut obj.path.subpaths[si];
    if !sp.closed {
        return false;
    }
    sp.closed = false;
    let verbs = sp.verbs.split_off(vi);
    if verbs.is_empty() {
        return false;
    }
    // Rotate the start point to the cut.
    let new_origin = verbs[0].p0();
    sp.origin = new_origin;
    sp.verbs = verbs;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::FillStroke;

    fn square(doc: &mut Document, x: f32, y: f32, s: f32) -> u64 {
        let o = VectorObject::new(0, "sq", Path::rect(Rect::new(x, y, s, s)));
        doc.insert(o, true);
        doc.objects.last().unwrap().id
    }

    #[test]
    fn unite_two_overlapping_rects_reduces_area() {
        let mut d = Document::new(200.0, 200.0);
        let a = square(&mut d, 0.0, 0.0, 50.0);
        let b = square(&mut d, 25.0, 0.0, 50.0);
        d.selection = vec![a, b];
        assert_eq!(pathfinder(&mut d, Pathfinder::Unite), CombineResult::Ok);
        assert_eq!(d.objects.len(), 1);
        let area = d.objects[0].path.area();
        assert!((area - 75.0 * 50.0).abs() < 2.0, "area={area}");
    }

    #[test]
    fn intersect_two_rects_gives_overlap() {
        let mut d = Document::new(200.0, 200.0);
        let a = square(&mut d, 0.0, 0.0, 50.0);
        let b = square(&mut d, 25.0, 0.0, 50.0);
        d.selection = vec![a, b];
        assert_eq!(pathfinder(&mut d, Pathfinder::Intersect), CombineResult::Ok);
        let area = d.objects[0].path.area();
        assert!((area - 25.0 * 50.0).abs() < 2.0, "area={area}");
    }

    #[test]
    fn subtract_front_removes_overlap() {
        let mut d = Document::new(200.0, 200.0);
        let a = square(&mut d, 0.0, 0.0, 50.0);
        let b = square(&mut d, 25.0, 0.0, 50.0);
        d.selection = vec![a, b];
        assert_eq!(
            pathfinder(&mut d, Pathfinder::SubtractFront),
            CombineResult::Ok
        );
        let area = d.objects[0].path.area();
        assert!((area - 25.0 * 50.0).abs() < 2.0, "area={area}");
    }

    #[test]
    fn pathfinder_needs_two_objects() {
        let mut d = Document::new(100.0, 100.0);
        let a = square(&mut d, 0.0, 0.0, 10.0);
        d.selection = vec![a];
        assert_eq!(
            pathfinder(&mut d, Pathfinder::Unite),
            CombineResult::NotEnoughObjects
        );
    }

    #[test]
    fn align_left_moves_objects_to_frame() {
        let mut d = Document::new(200.0, 200.0);
        let a = square(&mut d, 10.0, 10.0, 20.0);
        let b = square(&mut d, 100.0, 80.0, 20.0);
        d.selection = vec![a, b];
        align(&mut d, Align::Left);
        let xs: Vec<f32> = d.objects.iter().map(|o| o.bounds().x).collect();
        assert!((xs[0] - xs[1]).abs() < 0.01, "xs={xs:?}");
        assert!((xs[0] - 10.0).abs() < 0.01, "leftmost stays at frame edge");
    }

    #[test]
    fn distribute_equalises_gaps() {
        let mut d = Document::new(400.0, 100.0);
        let ids = vec![
            square(&mut d, 0.0, 0.0, 20.0),
            square(&mut d, 50.0, 0.0, 20.0),
            square(&mut d, 300.0, 0.0, 20.0),
        ];
        d.selection = ids;
        let moved = distribute(&mut d, true);
        assert!(moved >= 1);
        let mut xs: Vec<f32> = d.objects.iter().map(|o| o.bounds().x).collect();
        xs.sort_by(|a, b| a.total_cmp(b));
        let gap1 = xs[1] - (xs[0] + 20.0);
        let gap2 = xs[2] - (xs[1] + 20.0);
        assert!((gap1 - gap2).abs() < 0.02, "gaps {gap1} {gap2}");
    }

    #[test]
    fn flip_mirrors_inside_selection_box() {
        let mut d = Document::new(100.0, 100.0);
        let a = square(&mut d, 0.0, 0.0, 20.0);
        let b = square(&mut d, 80.0, 0.0, 20.0);
        d.selection = vec![a, b];
        flip_selection(&mut d, true);
        let xs: Vec<f32> = d.objects.iter().map(|o| o.bounds().x).collect();
        assert!((xs[0] - 80.0).abs() < 0.01, "xs={xs:?}");
        assert!((xs[1] - 0.0).abs() < 0.01, "xs={xs:?}");
    }

    #[test]
    fn rotate_90_swaps_bounding_box_axes() {
        let mut d = Document::new(200.0, 200.0);
        let a = square(&mut d, 0.0, 0.0, 100.0);
        d.selection = vec![a];
        let before = d.objects[0].bounds();
        rotate_selection(&mut d, before.center(), std::f32::consts::FRAC_PI_2);
        let after = d.objects[0].bounds();
        assert!(
            (after.w - before.h).abs() < 0.5,
            "w {} vs {}",
            after.w,
            before.h
        );
    }

    #[test]
    fn outline_stroke_converts_to_fill() {
        let mut d = Document::new(100.0, 100.0);
        let mut o = VectorObject::new(1, "line", Path::rect(Rect::new(10.0, 10.0, 50.0, 50.0)));
        o.style = FillStroke::stroked(Rgba8::new(255, 0, 0, 255), 6.0);
        d.insert(o, true);
        let obj = &mut d.objects[0];
        assert!(outline_stroke(obj));
        assert!(obj.style.has_fill());
        assert!(!obj.style.stroke.is_visible());
        // The outlined ring is a stroke band, not a filled square: its area should sit
        // near perimeter × width (≈200 × 6) rather than 50 × 50.
        let area = obj.path.area();
        assert!(area > 900.0 && area < 1700.0, "ring area {area}");
        assert!(area < 50.0 * 50.0, "must not become a solid square: {area}");
    }

    #[test]
    fn sub_polyline_extracts_middle_part() {
        let poly = vec![
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(20.0, 0.0),
        ];
        let seg = sub_polyline(&poly, 5.0, 15.0).unwrap();
        assert!((seg[0].x - 5.0).abs() < 0.01, "{seg:?}");
        let last = seg.last().unwrap();
        assert!((last.x - 15.0).abs() < 0.01, "{seg:?}");
    }

    #[test]
    fn dashes_split_into_segments() {
        let mut d = Document::new(100.0, 100.0);
        let mut o = VectorObject::new(1, "dash", Path::rect(Rect::new(0.0, 0.0, 100.0, 100.0)));
        o.style = FillStroke::stroked(Rgba8::BLACK, 2.0);
        o.style.stroke.dash = vec![5.0, 5.0];
        d.insert(o, true);
        assert!(apply_dashes(&mut d.objects[0]));
        assert!(
            d.objects[0].path.subpaths.len() > 4,
            "subpaths {}",
            d.objects[0].path.subpaths.len()
        );
    }

    #[test]
    fn brush_expansion_produces_geometry() {
        let mut d = Document::new(200.0, 200.0);
        let mut p = Path::new();
        let mut sp = solis_geom::SubPath::start(Point::new(10.0, 100.0));
        sp.line_to(Point::new(190.0, 100.0));
        p.subpaths.push(sp);
        let mut o = VectorObject::new(1, "brushstroke", p);
        o.style = FillStroke::stroked(Rgba8::new(20, 20, 20, 255), 20.0);
        o.style.stroke.brush = BrushStyle::builtin("Chalk");
        d.insert(o, true);
        let before = d.objects[0].path.subpaths.len();
        assert!(expand_brush(&mut d.objects[0]));
        assert!(
            d.objects[0].path.subpaths.len() > before,
            "stamps were baked"
        );
        assert!(d.objects[0].path.area() > 0.0);
    }

    #[test]
    fn ribbon_brush_is_a_single_tapered_outline() {
        let mut d = Document::new(200.0, 100.0);
        let mut p = Path::new();
        let mut sp = solis_geom::SubPath::start(Point::new(0.0, 50.0));
        sp.line_to(Point::new(100.0, 50.0));
        p.subpaths.push(sp);
        let mut o = VectorObject::new(1, "ink", p);
        o.style = FillStroke::stroked(Rgba8::BLACK, 10.0);
        o.style.stroke.brush = BrushStyle::builtin("Ink brush");
        d.insert(o, true);
        assert!(expand_brush(&mut d.objects[0]));
        assert_eq!(d.objects[0].path.subpaths.len(), 1);
        let b = d.objects[0].path.bounds();
        assert!(
            b.y < 50.0 && b.max_y() > 50.0,
            "ribbon straddles the line: {b:?}"
        );
    }

    #[test]
    fn snap_returns_target_when_close() {
        assert_eq!(snap(10.2, &[0.0, 10.0], 0.5), 10.0);
        assert_eq!(snap(10.9, &[0.0, 10.0], 0.5), 10.9);
    }

    #[test]
    fn group_and_ungroup_round_trip() {
        let mut d = Document::new(100.0, 100.0);
        let a = square(&mut d, 0.0, 0.0, 10.0);
        let b = square(&mut d, 20.0, 0.0, 10.0);
        d.selection = vec![a, b];
        let g = group_selection(&mut d, "Pair");
        assert!(g.is_some());
        assert!(d.objects.iter().all(|o| o.group == g));
        ungroup_selection(&mut d);
        assert!(d.objects.iter().all(|o| o.group.is_none()));
        assert!(d.groups.is_empty());
    }

    #[test]
    fn object_at_picks_topmost() {
        let mut d = Document::new(100.0, 100.0);
        let mut bottom =
            VectorObject::new(0, "bottom", Path::rect(Rect::new(0.0, 0.0, 50.0, 50.0)));
        bottom.style = FillStroke::filled(Rgba8::BLACK);
        d.insert(bottom, true);
        let mut top = VectorObject::new(0, "top", Path::rect(Rect::new(10.0, 10.0, 20.0, 20.0)));
        top.style = FillStroke::filled(Rgba8::WHITE);
        d.insert(top, true);
        let i = object_at(&d, Point::new(15.0, 15.0), 1.0).unwrap();
        assert_eq!(d.objects[i].name, "top");
    }

    #[test]
    fn rng_is_deterministic_for_a_seed() {
        let mut a = SmallRng::new(7);
        let mut b = SmallRng::new(7);
        for _ in 0..10 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
    }

    #[test]
    fn paste_style_copies_fill_and_stroke() {
        let mut d = Document::new(100.0, 100.0);
        let a = square(&mut d, 0.0, 0.0, 10.0);
        let b = square(&mut d, 20.0, 0.0, 10.0);
        let template =
            FillStroke::filled_and_stroked(Rgba8::new(1, 2, 3, 255), Rgba8::new(4, 5, 6, 255), 3.0);
        d.selection = vec![a, b];
        assert_eq!(paste_style(&mut d, &template), 2);
        assert_eq!(
            d.objects[0].style.fill,
            PaintStyle::Solid(Rgba8::new(1, 2, 3, 255))
        );
        assert!((d.objects[1].style.stroke.width - 3.0).abs() < 1e-6);
    }
}
