//! Tool definitions and tool state for Solis Canvas.

use solis_color::Rgba8;
use solis_geom::{Point, Rect};
use solis_image::brush::Brush;
use solis_image::selection::Selection;
use solis_image::Surface;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Tool {
    Move,
    RectSelect,
    EllipseSelect,
    Lasso,
    PolySelect,
    MagicWand,
    Crop,
    Brush,
    Eraser,
    Clone,
    Healing,
    Gradient,
    Fill,
    Picker,
    Text,
    ShapeRect,
    ShapeEllipse,
    ShapeLine,
    Pen,
    Hand,
    Zoom,
}

impl Tool {
    pub const ALL: [Tool; 21] = [
        Tool::Move,
        Tool::RectSelect,
        Tool::EllipseSelect,
        Tool::Lasso,
        Tool::PolySelect,
        Tool::MagicWand,
        Tool::Crop,
        Tool::Brush,
        Tool::Eraser,
        Tool::Clone,
        Tool::Healing,
        Tool::Gradient,
        Tool::Fill,
        Tool::Picker,
        Tool::Text,
        Tool::ShapeRect,
        Tool::ShapeEllipse,
        Tool::ShapeLine,
        Tool::Pen,
        Tool::Hand,
        Tool::Zoom,
    ];

    /// The toolbar icon for this tool.
    ///
    /// These are embedded PNGs, not font glyphs: the previous implementation used
    /// Unicode dingbats, none of which exist in egui's bundled fonts, so every
    /// tool button drew an empty box.
    pub fn icon(self) -> solis_ui::icons::Icon {
        use solis_ui::icons::Icon;
        match self {
            Tool::Move => Icon::MOVE,
            Tool::RectSelect => Icon::RECT_SELECT,
            Tool::EllipseSelect => Icon::ELLIPSE_SELECT,
            Tool::Lasso => Icon::LASSO,
            Tool::PolySelect => Icon::POLY_SELECT,
            Tool::MagicWand => Icon::MAGIC_WAND,
            Tool::Crop => Icon::CROP,
            Tool::Brush => Icon::BRUSH,
            Tool::Eraser => Icon::ERASER,
            Tool::Clone => Icon::CLONE,
            Tool::Healing => Icon::HEALING,
            Tool::Gradient => Icon::GRADIENT,
            Tool::Fill => Icon::FILL,
            Tool::Picker => Icon::PICKER,
            Tool::Text => Icon::TEXT,
            Tool::ShapeRect => Icon::SHAPE_RECT,
            Tool::ShapeEllipse => Icon::SHAPE_ELLIPSE,
            Tool::ShapeLine => Icon::SHAPE_LINE,
            Tool::Pen => Icon::PEN,
            Tool::Hand => Icon::HAND,
            Tool::Zoom => Icon::ZOOM,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Move => "Move",
            Tool::RectSelect => "Rectangular Marquee",
            Tool::EllipseSelect => "Elliptical Marquee",
            Tool::Lasso => "Lasso",
            Tool::PolySelect => "Polygonal Lasso",
            Tool::MagicWand => "Magic Wand",
            Tool::Crop => "Crop",
            Tool::Brush => "Brush",
            Tool::Eraser => "Eraser",
            Tool::Clone => "Clone Stamp",
            Tool::Healing => "Spot Healing",
            Tool::Gradient => "Gradient",
            Tool::Fill => "Paint Bucket",
            Tool::Picker => "Eyedropper",
            Tool::Text => "Type",
            Tool::ShapeRect => "Rectangle",
            Tool::ShapeEllipse => "Ellipse",
            Tool::ShapeLine => "Line",
            Tool::Pen => "Pen",
            Tool::Hand => "Hand",
            Tool::Zoom => "Zoom",
        }
    }

    pub fn shortcut(self) -> Option<&'static str> {
        Some(match self {
            Tool::Move => "V",
            Tool::RectSelect => "M",
            Tool::EllipseSelect => "Shift+M",
            Tool::Lasso => "L",
            Tool::PolySelect => "Shift+L",
            Tool::MagicWand => "W",
            Tool::Crop => "C",
            Tool::Brush => "B",
            Tool::Eraser => "E",
            Tool::Clone => "S",
            Tool::Healing => "J",
            Tool::Gradient => "G",
            Tool::Fill => "K",
            Tool::Picker => "I",
            Tool::Text => "T",
            Tool::ShapeRect => "U",
            Tool::ShapeEllipse => "Shift+U",
            Tool::ShapeLine => "Shift+U",
            Tool::Pen => "P",
            Tool::Hand => "H",
            Tool::Zoom => "Z",
        })
    }

    pub fn is_selection(self) -> bool {
        matches!(
            self,
            Tool::RectSelect
                | Tool::EllipseSelect
                | Tool::Lasso
                | Tool::PolySelect
                | Tool::MagicWand
        )
    }

    pub fn paints(self) -> bool {
        matches!(
            self,
            Tool::Brush | Tool::Eraser | Tool::Clone | Tool::Healing
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
    Replace,
    Add,
    Subtract,
    Intersect,
}

impl SelectMode {
    pub fn label(self) -> &'static str {
        match self {
            SelectMode::Replace => "New",
            SelectMode::Add => "Add",
            SelectMode::Subtract => "Subtract",
            SelectMode::Intersect => "Intersect",
        }
    }
}

/// Brush engine settings exposed in the options bar.
#[derive(Debug, Clone)]
pub struct BrushSettings {
    pub brush: Brush,
    pub color: Rgba8,
    pub secondary: Rgba8,
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self {
            brush: Brush::default(),
            color: Rgba8::BLACK,
            secondary: Rgba8::WHITE,
        }
    }
}

/// Gradient stop ramp.
#[derive(Debug, Clone)]
pub struct GradientSettings {
    pub stops: Vec<(f32, Rgba8)>,
    pub radial: bool,
    pub reverse: bool,
}

impl Default for GradientSettings {
    fn default() -> Self {
        Self {
            stops: vec![(0.0, Rgba8::WHITE), (1.0, Rgba8::BLACK)],
            radial: false,
            reverse: false,
        }
    }
}

impl GradientSettings {
    pub fn builtin(name: &str) -> Self {
        let stops = match name {
            "Black to white" => vec![(0.0, Rgba8::BLACK), (1.0, Rgba8::WHITE)],
            "Foreground to background" => vec![(0.0, Rgba8::BLACK), (1.0, Rgba8::WHITE)],
            "Sunset" => vec![
                (0.0, Rgba8::new(255, 210, 90, 255)),
                (0.45, Rgba8::new(250, 120, 60, 255)),
                (1.0, Rgba8::new(60, 30, 90, 255)),
            ],
            "Ocean" => vec![
                (0.0, Rgba8::new(10, 40, 80, 255)),
                (0.5, Rgba8::new(40, 150, 190, 255)),
                (1.0, Rgba8::new(220, 245, 250, 255)),
            ],
            "Transparency" => vec![
                (0.0, Rgba8::new(0, 0, 0, 255)),
                (1.0, Rgba8::new(0, 0, 0, 0)),
            ],
            _ => vec![(0.0, Rgba8::WHITE), (1.0, Rgba8::BLACK)],
        };
        Self {
            stops,
            radial: false,
            reverse: false,
        }
    }

    pub const PRESETS: [&'static str; 5] = [
        "Black to white",
        "Foreground to background",
        "Sunset",
        "Ocean",
        "Transparency",
    ];
}

/// In-progress pointer gesture.
#[derive(Debug, Clone)]
pub enum Gesture {
    None,
    Rect {
        start: Point,
        current: Point,
    },
    Ellipse {
        start: Point,
        current: Point,
    },
    Lasso {
        points: Vec<Point>,
    },
    Poly {
        points: Vec<Point>,
        current: Point,
    },
    Gradient {
        start: Point,
        current: Point,
    },
    Crop {
        start: Point,
        current: Point,
    },
    Stroke {
        last: Point,
    },
    /// Clone source offset captured on Alt+click.
    CloneSource {
        offset: Point,
    },
    Text {
        start: Point,
    },
    Shape {
        start: Point,
        current: Point,
    },
    Transform {
        start: Point,
        current: Point,
        layer_offset: [i32; 2],
    },
}

impl Gesture {
    pub fn is_active(&self) -> bool {
        !matches!(self, Gesture::None)
    }
}

/// Turn a drag rectangle into an integer pixel rect clamped to the document.
pub fn drag_rect(a: Point, b: Point, doc_w: u32, doc_h: u32) -> Rect {
    let x0 = a.x.min(b.x).floor().clamp(0.0, doc_w as f32);
    let y0 = a.y.min(b.y).floor().clamp(0.0, doc_h as f32);
    let x1 = a.x.max(b.x).ceil().clamp(0.0, doc_w as f32);
    let y1 = a.y.max(b.y).ceil().clamp(0.0, doc_h as f32);
    Rect::new(x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0))
}

/// Build a selection from the active gesture with the requested combine mode.
pub fn gesture_selection(
    gesture: &Gesture,
    tool: Tool,
    mode: SelectMode,
    existing: Option<&Selection>,
    doc_w: u32,
    doc_h: u32,
) -> Option<Selection> {
    let mut sel = match (tool, gesture) {
        (Tool::RectSelect, Gesture::Rect { start, current })
        | (Tool::Crop, Gesture::Crop { start, current }) => {
            Selection::rect(doc_w, doc_h, drag_rect(*start, *current, doc_w, doc_h))
        }
        (Tool::EllipseSelect, Gesture::Ellipse { start, current }) => {
            Selection::ellipse(doc_w, doc_h, drag_rect(*start, *current, doc_w, doc_h))
        }
        (Tool::Lasso, Gesture::Lasso { points }) => {
            let mut path = solis_geom::Path::new();
            if points.len() >= 2 {
                let mut sp = solis_geom::SubPath::start(points[0]);
                for p in &points[1..] {
                    sp.line_to(*p);
                }
                sp.close();
                path.subpaths.push(sp);
            }
            Selection::polygon(doc_w, doc_h, &path)
        }
        (Tool::PolySelect, Gesture::Poly { points, .. }) => {
            let mut path = solis_geom::Path::new();
            if points.len() >= 2 {
                let mut sp = solis_geom::SubPath::start(points[0]);
                for p in &points[1..] {
                    sp.line_to(*p);
                }
                sp.close();
                path.subpaths.push(sp);
            }
            Selection::polygon(doc_w, doc_h, &path)
        }
        _ => return None,
    };
    if let Some(existing) = existing {
        match mode {
            SelectMode::Replace => {}
            SelectMode::Add => sel.union(existing),
            SelectMode::Subtract => {
                let mut e = existing.clone();
                e.subtract(&sel);
                sel = e;
            }
            SelectMode::Intersect => {
                let mut e = existing.clone();
                e.intersect(&sel);
                sel = e;
            }
        }
    }
    Some(sel)
}

/// Magic-wand selection by colour similarity (flood fill in colour space).
pub fn magic_wand(surface: &Surface, seed: Point, tolerance: f32) -> Selection {
    let w = surface.width;
    let h = surface.height;
    let mut sel = Selection::empty(w, h);
    let sx = seed.x.floor() as i64;
    let sy = seed.y.floor() as i64;
    if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
        return sel;
    }
    let target = surface.get(sx as u32, sy as u32).to_f32();
    let tol = (tolerance.clamp(0.0, 1.0)) * 1.732;
    let limit = |c: solis_color::Rgba8| -> bool {
        let v = c.to_f32();
        let d =
            ((v[0] - target[0]).powi(2) + (v[1] - target[1]).powi(2) + (v[2] - target[2]).powi(2))
                .sqrt();
        d <= tol
    };
    // Scanline flood fill with an explicit stack (no recursion: bounded memory).
    let mut stack = vec![(sx as u32, sy as u32)];
    while let Some((x, y)) = stack.pop() {
        let idx = (y * w + x) as usize;
        if sel.mask[idx] != 0 {
            continue;
        }
        if !limit(surface.get(x, y)) {
            continue;
        }
        sel.mask[idx] = 255;
        if x > 0 {
            stack.push((x - 1, y));
        }
        if x + 1 < w {
            stack.push((x + 1, y));
        }
        if y > 0 {
            stack.push((x, y - 1));
        }
        if y + 1 < h {
            stack.push((x, y + 1));
        }
    }
    sel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_rect_normalises_and_clamps() {
        let r = drag_rect(Point::new(30.0, 40.0), Point::new(10.0, 5.0), 50, 50);
        assert_eq!((r.x, r.y, r.w, r.h), (10.0, 5.0, 20.0, 35.0));
        let r2 = drag_rect(Point::new(-20.0, -20.0), Point::new(100.0, 100.0), 50, 50);
        assert!(r2.x >= 0.0 && r2.max_x() <= 50.0);
    }

    #[test]
    fn selection_modes_combine() {
        let doc = 10;
        let existing = Selection::rect(doc, doc, Rect::new(0.0, 0.0, 5.0, 5.0));
        let g = Gesture::Rect {
            start: Point::new(2.0, 2.0),
            current: Point::new(8.0, 8.0),
        };
        let add = gesture_selection(
            &g,
            Tool::RectSelect,
            SelectMode::Add,
            Some(&existing),
            doc,
            doc,
        )
        .unwrap();
        assert_eq!(add.at(0, 0), 255);
        assert_eq!(add.at(7, 7), 255);
        let sub = gesture_selection(
            &g,
            Tool::RectSelect,
            SelectMode::Subtract,
            Some(&existing),
            doc,
            doc,
        )
        .unwrap();
        assert_eq!(sub.at(0, 0), 255);
        assert_eq!(sub.at(3, 3), 0);
        let inter = gesture_selection(
            &g,
            Tool::RectSelect,
            SelectMode::Intersect,
            Some(&existing),
            doc,
            doc,
        )
        .unwrap();
        assert_eq!(inter.at(3, 3), 255);
        assert_eq!(inter.at(7, 7), 0);
    }

    #[test]
    fn magic_wand_selects_contiguous_region() {
        let mut s = Surface::filled(8, 8, Rgba8::new(255, 0, 0, 255));
        for y in 0..4 {
            for x in 0..4 {
                s.set(x, y, Rgba8::new(0, 0, 255, 255));
            }
        }
        let sel = magic_wand(&s, Point::new(1.0, 1.0), 0.1);
        assert_eq!(sel.at(0, 0), 255);
        assert_eq!(sel.at(3, 3), 255);
        assert_eq!(sel.at(5, 5), 0);
    }

    #[test]
    fn every_tool_has_a_distinct_icon() {
        let mut seen = std::collections::HashSet::new();
        for t in Tool::ALL {
            assert!(seen.insert(t.icon().name), "duplicate icon for {:?}", t);
        }
    }

    #[test]
    fn every_tool_icon_exists_in_the_atlas() {
        // Catches a tool that points at an icon name the atlas never embedded.
        for t in Tool::ALL {
            assert!(
                solis_ui::icons::Icon::by_name(t.icon().name).is_some(),
                "tool {:?} maps to an icon that is not in the atlas",
                t
            );
        }
    }
}
