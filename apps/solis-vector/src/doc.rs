//! Vector illustration document model: artboards, layers, objects, styles,
//! live shapes, gradients and text.
//!
//! Everything here is plain data + pure functions so it can be unit-tested without
//! a graphics context. Rendering lives in [`crate::render`], editing operations in
//! [`crate::ops`], file I/O in [`crate::fileio`].

use serde::{Deserialize, Serialize};
use solis_color::Rgba8;
use solis_geom::stroke::{LineCap, LineJoin, StrokeStyle};
use solis_geom::{Affine, Path, Point, Rect};
use solis_text::TextStyle;

/// Kind of paint used to fill or stroke an object.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum PaintStyle {
    None,
    Solid(Rgba8),
    /// Linear gradient along the axis `from` -> `to` in object space.
    Linear {
        from: Point,
        to: Point,
        stops: Vec<(f32, Rgba8)>,
    },
    /// Radial gradient centred at `center` with `radius` in object space.
    Radial {
        center: Point,
        radius: f32,
        stops: Vec<(f32, Rgba8)>,
    },
}

impl Default for PaintStyle {
    fn default() -> Self {
        PaintStyle::Solid(Rgba8::BLACK)
    }
}

impl PaintStyle {
    pub fn is_visible(&self) -> bool {
        !matches!(self, PaintStyle::None)
    }

    /// An approximate single colour for swatches and thumbnails.
    pub fn average_color(&self) -> Rgba8 {
        match self {
            PaintStyle::None => Rgba8::TRANSPARENT,
            PaintStyle::Solid(c) => *c,
            PaintStyle::Linear { stops, .. } | PaintStyle::Radial { stops, .. } => {
                if stops.is_empty() {
                    Rgba8::TRANSPARENT
                } else {
                    let mut acc = [0f32; 4];
                    for (_, c) in stops {
                        let f = c.to_f32();
                        for k in 0..4 {
                            acc[k] += f[k];
                        }
                    }
                    let n = stops.len() as f32;
                    Rgba8::from_f32(acc[0] / n, acc[1] / n, acc[2] / n, acc[3] / n)
                }
            }
        }
    }

    /// Build the four-stop black/foreground ramp used by the default gradient picker.
    pub fn two_stop_linear(from: Point, to: Point, a: Rgba8, b: Rgba8) -> Self {
        PaintStyle::Linear {
            from,
            to,
            stops: vec![(0.0, a), (1.0, b)],
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            PaintStyle::None => "None",
            PaintStyle::Solid(_) => "Solid",
            PaintStyle::Linear { .. } => "Linear gradient",
            PaintStyle::Radial { .. } => "Radial gradient",
        }
    }

    /// Convert to a linear gradient from `from` to `to`, keeping solid colours as stops.
    pub fn to_linear(&self, from: Point, to: Point) -> PaintStyle {
        let (a, b) = match self {
            PaintStyle::Solid(c) => (*c, *c),
            PaintStyle::Linear { stops, .. } | PaintStyle::Radial { stops, .. } => {
                let a = stops.first().map(|s| s.1).unwrap_or(Rgba8::BLACK);
                let b = stops.last().map(|s| s.1).unwrap_or(Rgba8::WHITE);
                (a, b)
            }
            PaintStyle::None => (Rgba8::BLACK, Rgba8::WHITE),
        };
        PaintStyle::Linear {
            from,
            to,
            stops: vec![(0.0, a), (1.0, b)],
        }
    }

    /// Convert to a radial gradient centred at `center` with `radius`.
    pub fn to_radial(&self, center: Point, radius: f32) -> PaintStyle {
        let (a, b) = match self {
            PaintStyle::Solid(c) => (*c, *c),
            PaintStyle::Linear { stops, .. } | PaintStyle::Radial { stops, .. } => {
                let a = stops.first().map(|s| s.1).unwrap_or(Rgba8::BLACK);
                let b = stops.last().map(|s| s.1).unwrap_or(Rgba8::WHITE);
                (a, b)
            }
            PaintStyle::None => (Rgba8::BLACK, Rgba8::WHITE),
        };
        PaintStyle::Radial {
            center,
            radius: radius.max(0.01),
            stops: vec![(0.0, a), (1.0, b)],
        }
    }

    /// True if this paint is a gradient (linear or radial).
    pub fn is_gradient(&self) -> bool {
        matches!(self, PaintStyle::Linear { .. } | PaintStyle::Radial { .. })
    }

    /// Gradient stops, empty for solid/none.
    pub fn stops(&self) -> &[(f32, Rgba8)] {
        match self {
            PaintStyle::Linear { stops, .. } | PaintStyle::Radial { stops, .. } => stops,
            _ => &[],
        }
    }

    /// Mutable gradient stops, `None` for solid/none.
    pub fn stops_mut(&mut self) -> Option<&mut Vec<(f32, Rgba8)>> {
        match self {
            PaintStyle::Linear { stops, .. } | PaintStyle::Radial { stops, .. } => Some(stops),
            _ => None,
        }
    }
}

/// Stroke parameters, split from the paint so fill and stroke are independent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StrokePaint {
    pub paint: PaintStyle,
    pub width: f32,
    pub join: LineJoin,
    pub cap: LineCap,
    pub miter_limit: f32,
    /// Dash pattern in document units; empty = solid.
    pub dash: Vec<f32>,
    /// Optional brush applied to the stroke instead of a plain outline.
    pub brush: Option<BrushStyle>,
}

impl Default for StrokePaint {
    fn default() -> Self {
        Self {
            paint: PaintStyle::None,
            width: 1.0,
            join: LineJoin::Miter,
            cap: LineCap::Butt,
            miter_limit: 4.0,
            dash: Vec::new(),
            brush: None,
        }
    }
}

impl StrokePaint {
    pub fn solid(color: Rgba8, width: f32) -> Self {
        Self {
            paint: PaintStyle::Solid(color),
            width,
            ..Default::default()
        }
    }
    pub fn style(&self) -> StrokeStyle {
        StrokeStyle {
            width: self.width,
            join: self.join,
            cap: self.cap,
            miter_limit: self.miter_limit,
        }
    }
    pub fn is_visible(&self) -> bool {
        self.paint.is_visible() && self.width > 0.0
    }

    /// Parse an SVG `stroke-dasharray`-style string ("4 2", "4,2") into the pattern.
    pub fn dash_from_str(s: &str) -> Vec<f32> {
        s.split([' ', ',', ';'])
            .filter_map(|t| t.trim().parse::<f32>().ok())
            .filter(|v| *v > 0.0)
            .collect()
    }

    /// Serialize the dash pattern back into a space-separated string.
    pub fn dash_to_str(&self) -> String {
        self.dash
            .iter()
            .map(|v| format!("{v:.2}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Named stroke width presets offered in the Properties panel.
pub const STROKE_WIDTHS: [f32; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];

/// Vector brush that wraps a stroke into a ribbon of geometry or repeated stamps.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BrushStyle {
    pub name: String,
    pub kind: BrushKind,
    /// Width relative to the stroke width (1.0 = same).
    pub scale: f32,
    /// Spacing between stamps along the path, in units of stamp radius.
    pub spacing: f32,
    /// Random scatter as a fraction of the stamp radius.
    pub scatter: f32,
    /// Rotation jitter in degrees (0 = follow the path tangent).
    pub angle_jitter: f32,
    /// Roundness of the stamp (1 = circle, 0.2 = flat calligraphic nib).
    pub roundness: f32,
    /// Nib angle in degrees for calligraphic brushes.
    pub nib_angle: f32,
    /// Deterministic seed for scatter so the result is reproducible.
    pub seed: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum BrushKind {
    /// Continuous ribbon outline (a tapered width profile).
    Ribbon,
    /// Repeated stamps along the path.
    Scatter,
    /// Flat calligraphic nib stamp.
    Calligraphic,
}

impl BrushStyle {
    pub fn builtin(name: &str) -> Option<Self> {
        let (kind, scale, spacing, scatter, jitter, roundness, nib) = match name {
            "Basic round" => (BrushKind::Calligraphic, 1.0, 0.25, 0.0, 0.0, 1.0, 0.0),
            "Calligraphy 45" => (BrushKind::Calligraphic, 1.0, 0.12, 0.0, 0.0, 0.25, 45.0),
            "Ink brush" => (BrushKind::Ribbon, 1.0, 0.2, 0.0, 0.0, 1.0, 0.0),
            "Dry brush" => (BrushKind::Scatter, 1.0, 0.6, 0.35, 25.0, 0.7, 0.0),
            "Chalk" => (BrushKind::Scatter, 1.2, 0.45, 0.5, 60.0, 0.5, 0.0),
            "Charcoal" => (BrushKind::Scatter, 1.4, 0.35, 0.7, 90.0, 0.45, 0.0),
            "Watercolor wash" => (BrushKind::Ribbon, 1.6, 0.3, 0.1, 0.0, 1.0, 0.0),
            "Bristle" => (BrushKind::Scatter, 1.0, 0.3, 0.25, 15.0, 0.3, 30.0),
            _ => return None,
        };
        Some(Self {
            name: name.to_string(),
            kind,
            scale,
            spacing,
            scatter,
            angle_jitter: jitter,
            roundness,
            nib_angle: nib,
            seed: 0x5EED,
        })
    }

    pub const PRESETS: [&'static str; 8] = [
        "Basic round",
        "Calligraphy 45",
        "Ink brush",
        "Dry brush",
        "Chalk",
        "Charcoal",
        "Watercolor wash",
        "Bristle",
    ];
}

/// A fill-only or stroke-only style bundle attached to an object.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FillStroke {
    pub fill: PaintStyle,
    #[serde(default)]
    pub fill_disabled: bool,
    pub stroke: StrokePaint,
    /// Overall object opacity multiplier (0..1).
    pub opacity: f32,
    /// Blend mode name (kept as a string so the model stays independent of the renderer).
    pub blend: String,
}

impl Default for FillStroke {
    /// An unpainted style: no fill, no stroke. (New objects get an explicit fill
    /// from the tool state, so a bare `FillStroke::default()` means "nothing".)
    fn default() -> Self {
        Self {
            fill: PaintStyle::None,
            fill_disabled: false,
            stroke: StrokePaint::default(),
            opacity: 1.0,
            blend: "Normal".into(),
        }
    }
}

impl FillStroke {
    pub fn filled(color: Rgba8) -> Self {
        Self {
            fill: PaintStyle::Solid(color),
            opacity: 1.0,
            blend: "Normal".into(),
            ..Default::default()
        }
    }
    pub fn stroked(color: Rgba8, width: f32) -> Self {
        Self {
            fill: PaintStyle::None,
            stroke: StrokePaint::solid(color, width),
            opacity: 1.0,
            blend: "Normal".into(),
            ..Default::default()
        }
    }
    pub fn filled_and_stroked(fill: Rgba8, stroke: Rgba8, width: f32) -> Self {
        Self {
            fill: PaintStyle::Solid(fill),
            stroke: StrokePaint::solid(stroke, width),
            opacity: 1.0,
            blend: "Normal".into(),
            ..Default::default()
        }
    }
    pub fn has_fill(&self) -> bool {
        !self.fill_disabled && self.fill.is_visible()
    }
}

/// Live shape parameters kept alongside the baked path so shapes stay editable.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum LiveShape {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        corner: f32,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
    },
    Polygon {
        cx: f32,
        cy: f32,
        r: f32,
        sides: u32,
        rotation: f32,
    },
    Star {
        cx: f32,
        cy: f32,
        r_outer: f32,
        r_inner: f32,
        points: u32,
        rotation: f32,
    },
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
    },
    Spiral {
        cx: f32,
        cy: f32,
        r: f32,
        turns: f32,
    },
    Arc {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        start_deg: f32,
        sweep_deg: f32,
    },
}

impl LiveShape {
    /// Bake the shape into a concrete [`Path`].
    pub fn to_path(&self) -> Path {
        match *self {
            LiveShape::Rect { x, y, w, h, corner } => rounded_rect(x, y, w, h, corner),
            LiveShape::Ellipse { cx, cy, rx, ry } => Path::ellipse(Point::new(cx, cy), rx, ry),
            LiveShape::Polygon {
                cx,
                cy,
                r,
                sides,
                rotation,
            } => polygon(Point::new(cx, cy), r, sides.max(3), rotation),
            LiveShape::Star {
                cx,
                cy,
                r_outer,
                r_inner,
                points,
                rotation,
            } => star(
                Point::new(cx, cy),
                r_outer,
                r_inner,
                points.max(3),
                rotation,
            ),
            LiveShape::Line { x0, y0, x1, y1 } => {
                let mut p = Path::new();
                let mut sp = solis_geom::SubPath::start(Point::new(x0, y0));
                sp.line_to(Point::new(x1, y1));
                p.subpaths.push(sp);
                p
            }
            LiveShape::Spiral { cx, cy, r, turns } => spiral(Point::new(cx, cy), r, turns),
            LiveShape::Arc {
                cx,
                cy,
                rx,
                ry,
                start_deg,
                sweep_deg,
            } => arc(Point::new(cx, cy), rx, ry, start_deg, sweep_deg),
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            LiveShape::Rect { .. } => "Rectangle",
            LiveShape::Ellipse { .. } => "Ellipse",
            LiveShape::Polygon { .. } => "Polygon",
            LiveShape::Star { .. } => "Star",
            LiveShape::Line { .. } => "Line",
            LiveShape::Spiral { .. } => "Spiral",
            LiveShape::Arc { .. } => "Arc",
        }
    }

    /// Nudge every control by a delta (used by the arrow keys).
    pub fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            LiveShape::Rect { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            LiveShape::Ellipse { cx, cy, .. }
            | LiveShape::Polygon { cx, cy, .. }
            | LiveShape::Star { cx, cy, .. }
            | LiveShape::Spiral { cx, cy, .. }
            | LiveShape::Arc { cx, cy, .. } => {
                *cx += dx;
                *cy += dy;
            }
            LiveShape::Line { x0, y0, x1, y1 } => {
                *x0 += dx;
                *y0 += dy;
                *x1 += dx;
                *y1 += dy;
            }
        }
    }
}

/// One drawable object.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VectorObject {
    pub id: u64,
    pub name: String,
    pub path: Path,
    pub style: FillStroke,
    /// Local transform applied after the path coordinates.
    pub transform: Affine,
    pub visible: bool,
    pub locked: bool,
    #[serde(default)]
    pub hidden_in_export: bool,
    /// Live shape parameters (None once the object has been freely edited).
    pub live: Option<LiveShape>,
    /// Text content for type objects; `path` holds the outlines when `text` is Some.
    #[serde(default)]
    pub text: Option<TextObject>,
    /// Group membership; objects sharing a contiguous run and the same group id
    /// render into one isolated group.
    #[serde(default)]
    pub group: Option<u64>,
    #[serde(default)]
    pub clipped: bool,
}

impl VectorObject {
    pub fn new(id: u64, name: impl Into<String>, path: Path) -> Self {
        Self {
            id,
            name: name.into(),
            path,
            style: FillStroke::filled(Rgba8::new(60, 120, 220, 255)),
            transform: Affine::IDENTITY,
            visible: true,
            locked: false,
            hidden_in_export: false,
            live: None,
            text: None,
            group: None,
            clipped: false,
        }
    }

    /// Path after the object's own transform.
    pub fn world_path(&self) -> Path {
        if self.transform.is_identity() {
            self.path.clone()
        } else {
            self.path.transformed(self.transform)
        }
    }

    /// Bounds in document space (stroke excluded).
    pub fn bounds(&self) -> Rect {
        self.world_path().bounds()
    }

    /// Bounds including the stroke width, which is what the selection handles show.
    pub fn visual_bounds(&self) -> Rect {
        let b = self.bounds();
        if self.style.stroke.is_visible() {
            b.expand(self.style.stroke.width * 0.5)
        } else {
            b
        }
    }

    pub fn hit_test(&self, p: Point, tolerance: f32) -> bool {
        if !self.visible {
            return false;
        }
        let wp = self.world_path();
        if self.style.has_fill() && wp.contains(p) {
            return true;
        }
        let slop = (self.style.stroke.width * 0.5).max(tolerance);
        near_path(&wp, p, slop)
    }

    /// True if the object's bounding box fully contains `r`.
    pub fn inside_rect(&self, r: Rect) -> bool {
        let b = self.bounds();
        b.x >= r.x && b.y >= r.y && b.max_x() <= r.max_x() && b.max_y() <= r.max_y()
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        if let Some(l) = &mut self.live {
            l.translate(dx, dy);
            self.path = l.to_path();
        } else {
            self.transform = self.transform.then(Affine::translate(dx, dy));
        }
    }

    /// Re-bake `path` from the live-shape parameters, if any.
    pub fn rebake(&mut self) {
        if let Some(l) = &self.live {
            self.path = l.to_path();
        }
    }
}

/// Text object payload: content plus the style used to lay it out.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TextObject {
    pub content: String,
    pub style: TextStyle,
    /// Wrap width in document units (0 = single line).
    pub max_width: f32,
    /// Optional baseline path for text-on-path; when set, glyphs follow it.
    pub on_path: Option<Path>,
    pub start_offset: f32,
}

/// Artboard: a named page area with its own size and background.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Artboard {
    pub name: String,
    pub width: f32,
    pub height: f32,
    pub background: Rgba8,
    /// Number of artboards is fixed at load; this is the active index.
    pub offset_x: f32,
    pub offset_y: f32,
}

impl Artboard {
    pub fn new(name: impl Into<String>, width: f32, height: f32) -> Self {
        Self {
            name: name.into(),
            width,
            height,
            background: Rgba8::WHITE,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
    pub fn rect(&self) -> Rect {
        Rect::new(self.offset_x, self.offset_y, self.width, self.height)
    }
}

/// A named group of objects (optional label for the layers panel).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupInfo {
    pub id: u64,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
}

/// The whole illustration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    pub width: f32,
    pub height: f32,
    /// Objects in bottom-to-top painting order.
    pub objects: Vec<VectorObject>,
    pub groups: Vec<GroupInfo>,
    pub artboards: Vec<Artboard>,
    pub active_artboard: usize,
    pub active_object: usize,
    pub next_id: u64,
    pub selection: Vec<u64>,
    /// Guides are kept as flat x/y coordinate lists in document space.
    pub guides_x: Vec<f32>,
    pub guides_y: Vec<f32>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new(800.0, 600.0)
    }
}

impl Document {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            objects: Vec::new(),
            groups: Vec::new(),
            artboards: vec![Artboard::new("Artboard 1", width, height)],
            active_artboard: 0,
            active_object: 0,
            next_id: 1,
            selection: Vec::new(),
            guides_x: Vec::new(),
            guides_y: Vec::new(),
        }
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn active(&self) -> Option<&VectorObject> {
        self.objects.get(self.active_object)
    }

    pub fn active_mut(&mut self) -> Option<&mut VectorObject> {
        self.objects.get_mut(self.active_object)
    }

    pub fn artboard(&self) -> &Artboard {
        &self.artboards[self
            .active_artboard
            .min(self.artboards.len().saturating_sub(1))]
    }

    pub fn insert(&mut self, mut obj: VectorObject, on_top: bool) -> usize {
        obj.id = self.alloc_id();
        let idx = if on_top {
            self.objects.len()
        } else {
            (self.active_object + 1).min(self.objects.len())
        };
        self.objects.insert(idx, obj);
        self.active_object = idx;
        idx
    }

    pub fn remove_selected(&mut self) -> usize {
        let len = self.objects.len();
        let sel: Vec<u64> = self.selection.clone();
        if sel.is_empty() {
            if self.objects.is_empty() {
                return 0;
            }
            let idx = self.active_object.min(self.objects.len() - 1);
            self.objects.remove(idx);
            self.active_object = idx
                .saturating_sub(1)
                .min(self.objects.len().saturating_sub(1));
            return len - self.objects.len();
        }
        self.objects.retain(|o| !sel.contains(&o.id));
        self.selection.clear();
        self.active_object = self.active_object.min(self.objects.len().saturating_sub(1));
        len - self.objects.len()
    }

    pub fn duplicate_selected(&mut self) -> usize {
        let ids: Vec<u64> = if self.selection.is_empty() {
            self.active().map(|o| o.id).into_iter().collect()
        } else {
            self.selection.clone()
        };
        let mut copies = Vec::new();
        for id in &ids {
            if let Some(o) = self.objects.iter().find(|o| o.id == *id) {
                let mut c = o.clone();
                c.transform = c.transform.then(Affine::translate(10.0, 10.0));
                copies.push(c);
            }
        }
        let n = copies.len();
        self.selection.clear();
        for mut c in copies {
            c.id = self.alloc_id();
            c.name = format!("{} copy", c.name);
            self.selection.push(c.id);
            self.objects.push(c);
        }
        if let Some(last) = self.selection.last().copied() {
            self.active_object = self.objects.iter().position(|o| o.id == last).unwrap_or(0);
        }
        n
    }

    /// Pure bounding box of all visible objects, ignoring the artboard.
    pub fn content_bounds(&self) -> Option<Rect> {
        let mut it = self
            .objects
            .iter()
            .filter(|o| o.visible)
            .map(|o| o.bounds());
        let first = it.next()?;
        Some(it.fold(first, |a, b| a.union(b)))
    }

    /// Object indices top-first, which is the order the layers panel shows.
    pub fn stack_indices(&self) -> Vec<usize> {
        (0..self.objects.len()).rev().collect()
    }

    pub fn selection_objects(&self) -> Vec<&VectorObject> {
        self.objects
            .iter()
            .filter(|o| self.is_selected(o.id))
            .collect()
    }

    /// Return the selection as object ids, falling back to the active object.
    pub fn selected_ids(&self) -> Vec<u64> {
        if self.selection.is_empty() {
            self.active().map(|o| o.id).into_iter().collect()
        } else {
            self.selection.clone()
        }
    }

    pub fn is_selected(&self, id: u64) -> bool {
        self.selection.contains(&id)
            || (self.selection.is_empty() && self.active().map(|o| o.id) == Some(id))
    }

    pub fn select_only(&mut self, id: u64) {
        self.selection = vec![id];
        if let Some(i) = self.objects.iter().position(|o| o.id == id) {
            self.active_object = i;
        }
    }

    pub fn select_all(&mut self) {
        self.selection = self
            .objects
            .iter()
            .filter(|o| !o.locked && o.visible)
            .map(|o| o.id)
            .collect();
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }
}

/// Tiny helper so `remove_selected` reads clearly.
struct Before {
    len: usize,
}

// ---------------------------------------------------------------- shape builders

/// Rectangle with optionally rounded corners (radius clamped to half the short side).
pub fn rounded_rect(x: f32, y: f32, w: f32, h: f32, corner: f32) -> Path {
    let r = corner.clamp(0.0, w.abs().min(h.abs()) * 0.5);
    if r <= 0.0001 {
        return Path::rect(Rect::new(x, y, w, h));
    }
    let k = 0.552_284_8 * r;
    let (x1, y1) = (x + w, y + h);
    let mut sp = solis_geom::SubPath::start(Point::new(x + r, y));
    // top edge, clockwise
    sp.line_to(Point::new(x1 - r, y));
    sp.cubic_to(
        Point::new(x1 - r + k, y),
        Point::new(x1, y + r - k),
        Point::new(x1, y + r),
    );
    sp.line_to(Point::new(x1, y1 - r));
    sp.cubic_to(
        Point::new(x1, y1 - r + k),
        Point::new(x1 - r + k, y1),
        Point::new(x1 - r, y1),
    );
    sp.line_to(Point::new(x + r, y1));
    sp.cubic_to(
        Point::new(x + r - k, y1),
        Point::new(x, y1 - r + k),
        Point::new(x, y1 - r),
    );
    sp.line_to(Point::new(x, y + r));
    sp.cubic_to(
        Point::new(x, y + r - k),
        Point::new(x + r - k, y),
        Point::new(x + r, y),
    );
    sp.close();
    let mut p = Path::new();
    p.subpaths.push(sp);
    p
}

/// Regular polygon; `rotation` is in degrees.
pub fn polygon(center: Point, radius: f32, sides: u32, rotation_deg: f32) -> Path {
    let n = sides.max(3);
    let mut p = Path::new();
    let mut sp = solis_geom::SubPath::start(poly_vertex(center, radius, 0, n, rotation_deg));
    for i in 1..n {
        sp.line_to(poly_vertex(center, radius, i, n, rotation_deg));
    }
    sp.close();
    p.subpaths.push(sp);
    p
}

fn poly_vertex(center: Point, r: f32, i: u32, n: u32, rot_deg: f32) -> Point {
    let a = rot_deg.to_radians() - std::f32::consts::FRAC_PI_2
        + i as f32 * std::f32::consts::TAU / n as f32;
    Point::new(center.x + r * a.cos(), center.y + r * a.sin())
}

/// Star with alternating outer/inner radii.
pub fn star(center: Point, r_outer: f32, r_inner: f32, points: u32, rotation_deg: f32) -> Path {
    let n = points.max(3) * 2;
    let mut p = Path::new();
    let mut sp = solis_geom::SubPath::start(poly_vertex(center, r_outer, 0, n, rotation_deg));
    for i in 1..n {
        let r = if i % 2 == 0 { r_outer } else { r_inner };
        sp.line_to(poly_vertex(center, r, i, n, rotation_deg));
    }
    sp.close();
    p.subpaths.push(sp);
    p
}

/// Archimedean spiral approximated with cubic segments, `turns` full rotations.
pub fn spiral(center: Point, radius: f32, turns: f32) -> Path {
    let turns = turns.max(0.1);
    let steps = ((turns * 24.0) as usize).max(8).min(2048);
    let mut p = Path::new();
    let mut sp = solis_geom::SubPath::start(center);
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let angle = t * turns * std::f32::consts::TAU;
        let r = radius * t;
        sp.line_to(Point::new(
            center.x + r * angle.cos(),
            center.y + r * angle.sin(),
        ));
    }
    p.subpaths.push(sp);
    p
}

/// Elliptical arc sampled into line segments.
pub fn arc(center: Point, rx: f32, ry: f32, start_deg: f32, sweep_deg: f32) -> Path {
    let steps = ((sweep_deg.abs() / 4.0).ceil() as u32).clamp(2, 720);
    let mut p = Path::new();
    let start = start_deg.to_radians();
    let mut sp = solis_geom::SubPath::start(Point::new(
        center.x + rx * start.cos(),
        center.y + ry * start.sin(),
    ));
    for i in 1..=steps {
        let a = (start_deg + sweep_deg * i as f32 / steps as f32).to_radians();
        sp.line_to(Point::new(center.x + rx * a.cos(), center.y + ry * a.sin()));
    }
    p.subpaths.push(sp);
    p
}

// ---------------------------------------------------------------- hit testing

/// Distance from `p` to the nearest flattened path segment, <= tolerance.
pub fn near_path(path: &Path, p: Point, tolerance: f32) -> bool {
    let tol2 = tolerance * tolerance;
    for poly in path.flatten(0.5) {
        for w in poly.windows(2) {
            if dist_to_segment(p, w[0], w[1]) <= tol2 {
                return true;
            }
        }
        if poly.len() == 1 && poly[0].dist(p) <= tolerance {
            return true;
        }
    }
    false
}

/// Squared distance from a point to a segment.
pub fn dist_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let ab = b.sub(a);
    let len2 = ab.dot(ab);
    if len2 < 1e-9 {
        let d = p.sub(a);
        return d.dot(d);
    }
    let t = p.sub(a).dot(ab) / len2;
    let t = t.clamp(0.0, 1.0);
    let proj = a.add(ab.scale(t));
    let d = p.sub(proj);
    d.dot(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_rect_clamps_corner_radius() {
        let p = rounded_rect(0.0, 0.0, 100.0, 40.0, 100.0);
        let b = p.bounds();
        assert!((b.w - 100.0).abs() < 0.01, "w={}", b.w);
        assert!((b.h - 40.0).abs() < 0.01, "h={}", b.h);
        // The rounded corner must pull the outline inside the corner point.
        assert!(
            !p.contains(Point::new(1.0, 1.0)),
            "corner should be rounded away"
        );
        assert!(p.contains(Point::new(50.0, 20.0)));
    }

    #[test]
    fn zero_corner_rect_matches_plain_rect() {
        let a = rounded_rect(0.0, 0.0, 10.0, 10.0, 0.0);
        let b = Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
        assert!((a.area() - b.area()).abs() < 0.01);
    }

    #[test]
    fn polygon_has_expected_vertex_count_and_radius() {
        let c = Point::new(50.0, 50.0);
        let p = polygon(c, 20.0, 6, 0.0);
        let flat = p.flatten(0.1);
        assert_eq!(flat.len(), 1);
        // Flatten of a closed polygon repeats the first point at the end.
        let verts = &flat[0];
        assert!(verts.len() >= 6);
        for v in verts {
            let d = v.dist(c);
            assert!((d - 20.0).abs() < 0.5, "radius {d}");
        }
    }

    #[test]
    fn star_alternates_radii() {
        let c = Point::new(0.0, 0.0);
        let p = star(c, 30.0, 12.0, 5, 0.0);
        let flat = p.flatten(0.1);
        let verts = &flat[0];
        let mut outer = 0;
        let mut inner = 0;
        // The flattened closed contour repeats its first point at the end, so only
        // count distinct vertices separated by more than a hair.
        let mut distinct: Vec<Point> = Vec::new();
        for v in verts {
            if distinct.last().map(|l| l.dist(*v) > 0.5).unwrap_or(true) {
                distinct.push(*v);
            }
        }
        if distinct.len() > 1 {
            let first = distinct[0];
            if distinct
                .last()
                .map(|l| l.dist(first) < 0.5)
                .unwrap_or(false)
            {
                distinct.pop();
            }
        }
        for v in &distinct {
            let d = v.dist(c);
            if (d - 30.0).abs() < 0.6 {
                outer += 1;
            } else if (d - 12.0).abs() < 0.6 {
                inner += 1;
            }
        }
        assert_eq!(outer, 5, "outer verts");
        assert_eq!(inner, 5, "inner verts");
    }

    #[test]
    fn spiral_starts_at_center_and_ends_on_radius() {
        let c = Point::new(10.0, 10.0);
        let p = spiral(c, 25.0, 2.5);
        let flat = p.flatten(0.2);
        let pts = &flat[0];
        assert!(pts[0].dist(c) < 0.5, "starts at centre");
        let last = pts.last().unwrap();
        assert!(
            (last.dist(c) - 25.0).abs() < 1.0,
            "ends on outer radius: {}",
            last.dist(c)
        );
    }

    #[test]
    fn arc_spans_requested_sweep() {
        let p = arc(Point::new(0.0, 0.0), 10.0, 10.0, 0.0, 90.0);
        let b = p.bounds();
        // A quarter circle from 0 to 90 degrees covers x in [0,10], y in [0,10].
        assert!(b.x > -0.5 && b.max_x() < 10.5, "x {:?}", b);
        assert!(b.y > -0.5 && b.max_y() < 10.5, "y {:?}", b);
    }

    #[test]
    fn live_shape_translate_moves_bounds() {
        let mut l = LiveShape::Rect {
            x: 0.0,
            y: 0.0,
            w: 20.0,
            h: 10.0,
            corner: 0.0,
        };
        let before = l.to_path().bounds();
        l.translate(30.0, 5.0);
        let after = l.to_path().bounds();
        assert!((after.x - (before.x + 30.0)).abs() < 0.01);
        assert!((after.y - (before.y + 5.0)).abs() < 0.01);
    }

    #[test]
    fn document_insert_allocates_ids_and_selects() {
        let mut d = Document::new(100.0, 100.0);
        let o = VectorObject::new(0, "Rect", Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0)));
        let idx = d.insert(o, true);
        assert_eq!(idx, 0);
        assert_eq!(d.objects[0].id, 1);
        assert_eq!(d.active_object, 0);
    }

    #[test]
    fn remove_selected_handles_selection_and_empty() {
        let mut d = Document::new(100.0, 100.0);
        for i in 0..3 {
            d.insert(
                VectorObject::new(
                    0,
                    format!("o{i}"),
                    Path::rect(Rect::new(i as f32, 0.0, 4.0, 4.0)),
                ),
                true,
            );
        }
        let ids: Vec<u64> = d.objects.iter().map(|o| o.id).collect();
        d.selection = vec![ids[0], ids[2]];
        let removed = d.remove_selected();
        assert_eq!(removed, 2);
        assert_eq!(d.objects.len(), 1);
        // Removing from an empty document must not panic.
        d.objects.clear();
        assert_eq!(d.remove_selected(), 0);
    }

    #[test]
    fn duplicate_offsets_and_renames() {
        let mut d = Document::new(100.0, 100.0);
        d.insert(
            VectorObject::new(0, "Shape", Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0))),
            true,
        );
        let n = d.duplicate_selected();
        assert_eq!(n, 1);
        assert_eq!(d.objects.len(), 2);
        assert!(d.objects[1].name.contains("copy"));
        assert!(d.objects[1].transform.e > 0.0);
    }

    #[test]
    fn hit_test_finds_filled_interior_and_misses_outside() {
        let mut o = VectorObject::new(1, "Square", Path::rect(Rect::new(0.0, 0.0, 50.0, 50.0)));
        o.style = FillStroke::filled(Rgba8::WHITE);
        assert!(o.hit_test(Point::new(25.0, 25.0), 1.0));
        assert!(!o.hit_test(Point::new(80.0, 25.0), 1.0));
    }

    #[test]
    fn hit_test_follows_stroke_only_object() {
        let mut p = Path::new();
        let mut sp = solis_geom::SubPath::start(Point::new(0.0, 0.0));
        sp.line_to(Point::new(100.0, 0.0));
        p.subpaths.push(sp);
        let mut o = VectorObject::new(1, "Line", p);
        o.style = FillStroke::stroked(Rgba8::BLACK, 4.0);
        assert!(o.hit_test(Point::new(50.0, 1.0), 1.0), "near the line");
        assert!(
            !o.hit_test(Point::new(50.0, 20.0), 1.0),
            "far from the line"
        );
        // Even far away, an unfilled interior is not "inside".
        assert!(!o.hit_test(Point::new(50.0, 0.0).add(Point::new(0.0, 30.0)), 0.5));
    }

    #[test]
    fn paint_style_average_color() {
        let g = PaintStyle::Linear {
            from: Point::new(0.0, 0.0),
            to: Point::new(10.0, 0.0),
            stops: vec![(0.0, Rgba8::BLACK), (1.0, Rgba8::WHITE)],
        };
        let c = g.average_color();
        assert!((c.r as i32 - 127).abs() <= 2);
        assert_eq!(PaintStyle::None.average_color(), Rgba8::TRANSPARENT);
    }

    #[test]
    fn inside_rect_requires_full_containment() {
        let o = VectorObject::new(1, "S", Path::rect(Rect::new(10.0, 10.0, 20.0, 20.0)));
        assert!(o.inside_rect(Rect::new(0.0, 0.0, 100.0, 100.0)));
        assert!(!o.inside_rect(Rect::new(15.0, 15.0, 50.0, 50.0)));
    }
}
