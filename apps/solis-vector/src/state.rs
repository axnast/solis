//! Non-UI application state for Solis Vector: preferences, tool state, selection
//! gesture handling, snapping, and the offline help entries.

use crate::doc::{Document, LiveShape};
use solis_geom::{Point, Rect};
use solis_ui::project::AppSettingsLite;

pub const APP_NAME: &str = "Solis Vector";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DOC_EXT: &str = "solisvector";

/// Active drawing tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    DirectSelect,
    Pen,
    Curvature,
    Pencil,
    Brush,
    Text,
    Rect,
    Ellipse,
    Polygon,
    Star,
    Line,
    Spiral,
    Arc,
    Eyedropper,
    Knife,
    Hand,
    Zoom,
}

impl Tool {
    pub const ALL: [Tool; 18] = [
        Tool::Select,
        Tool::DirectSelect,
        Tool::Pen,
        Tool::Curvature,
        Tool::Pencil,
        Tool::Brush,
        Tool::Text,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Polygon,
        Tool::Star,
        Tool::Line,
        Tool::Spiral,
        Tool::Arc,
        Tool::Eyedropper,
        Tool::Knife,
        Tool::Hand,
        Tool::Zoom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Selection",
            Tool::DirectSelect => "Direct Selection",
            Tool::Pen => "Pen",
            Tool::Curvature => "Curvature",
            Tool::Pencil => "Pencil",
            Tool::Brush => "Paintbrush",
            Tool::Text => "Type",
            Tool::Rect => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Polygon => "Polygon",
            Tool::Star => "Star",
            Tool::Line => "Line Segment",
            Tool::Spiral => "Spiral",
            Tool::Arc => "Arc",
            Tool::Eyedropper => "Eyedropper",
            Tool::Knife => "Knife",
            Tool::Hand => "Hand",
            Tool::Zoom => "Zoom",
        }
    }

    /// The toolbar icon for this tool (an embedded PNG, not a font glyph).
    pub fn icon(self) -> solis_ui::icons::Icon {
        use solis_ui::icons::Icon;
        match self {
            Tool::Select => Icon::MOVE,
            Tool::DirectSelect => Icon::DIRECT_SELECT,
            Tool::Pen => Icon::PEN,
            Tool::Curvature => Icon::CURVATURE,
            Tool::Pencil => Icon::PENCIL,
            Tool::Brush => Icon::BRUSH,
            Tool::Text => Icon::TEXT,
            Tool::Rect => Icon::SHAPE_RECT,
            Tool::Ellipse => Icon::SHAPE_ELLIPSE,
            Tool::Polygon => Icon::POLYGON,
            Tool::Star => Icon::STAR,
            Tool::Line => Icon::SHAPE_LINE,
            Tool::Spiral => Icon::SPIRAL,
            Tool::Arc => Icon::ARC,
            Tool::Eyedropper => Icon::PICKER,
            Tool::Knife => Icon::KNIFE,
            Tool::Hand => Icon::HAND,
            Tool::Zoom => Icon::ZOOM,
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Tool::Select => "V",
            Tool::DirectSelect => "A",
            Tool::Pen => "P",
            Tool::Curvature => "`",
            Tool::Pencil => "N",
            Tool::Brush => "B",
            Tool::Text => "T",
            Tool::Rect => "M",
            Tool::Ellipse => "L",
            Tool::Polygon => "U",
            Tool::Star => "Shift+U",
            Tool::Line => "\\",
            Tool::Spiral => "Shift+S",
            Tool::Arc => "C",
            Tool::Eyedropper => "I",
            Tool::Knife => "Shift+C",
            Tool::Hand => "H",
            Tool::Zoom => "Z",
        }
    }

    /// True for tools that create a shape by dragging out a rectangle.
    pub fn is_drag_shape(self) -> bool {
        matches!(
            self,
            Tool::Rect
                | Tool::Ellipse
                | Tool::Polygon
                | Tool::Star
                | Tool::Line
                | Tool::Spiral
                | Tool::Arc
        )
    }

    /// True for tools that create a path by clicking points.
    pub fn is_click_path(self) -> bool {
        matches!(self, Tool::Pen | Tool::Curvature | Tool::Pencil)
    }

    pub fn paints(self) -> bool {
        matches!(self, Tool::Brush | Tool::Pencil)
    }
}

/// An in-progress pointer gesture.
#[derive(Debug, Clone, PartialEq)]
pub enum Gesture {
    None,
    /// Dragging out a live shape from `start` to `current`.
    Shape {
        start: Point,
        current: Point,
    },
    /// Rubber-band marquee for selection.
    Marquee {
        start: Point,
        current: Point,
    },
    /// Moving the selection.
    Move {
        last: Point,
    },
    /// Freehand stroke being collected (pencil / brush).
    Freehand {
        points: Vec<Point>,
    },
    /// Pen tool: clicked anchor points so far.
    PenPath {
        points: Vec<Point>,
        current: Option<Point>,
    },
    /// Dragging a transform handle of the selection box.
    Scale {
        pivot: Point,
        start: Point,
        handle: u8,
    },
    /// Rotating around the selection centre.
    Rotate {
        center: Point,
        start_angle: f32,
    },
    /// A polygon lasso for knife/mask use (currently unused by tools).
    Lasso {
        points: Vec<Point>,
    },
}

impl Gesture {
    pub fn is_active(&self) -> bool {
        !matches!(self, Gesture::None)
    }
}

/// Canvas-level preferences persisted in the project settings `extra` blob.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Prefs {
    /// Pixels per document unit for the on-screen proof (0 = auto from zoom).
    pub proof_scale: f32,
    /// Autosave interval in minutes (0 disables).
    pub autosave_minutes: u32,
    /// Undo history depth.
    pub undo_depth: u32,
    /// Snap points to guides/artboard edges.
    pub snap_guides: bool,
    /// Snap distance in screen pixels.
    pub snap_px: f32,
    /// Show rulers.
    pub rulers: bool,
    /// Show the artboard background.
    pub show_artboard_bg: bool,
    /// Show guides.
    pub show_guides: bool,
    /// Default JPEG/WebP quality for raster export.
    pub export_quality: u8,
    /// Default raster export scale (1.0 = 1 px per unit).
    pub export_scale: f32,
    /// Number of sides for the Polygon tool.
    pub polygon_sides: u32,
    /// Number of points for the Star tool.
    pub star_points: u32,
    /// Inner radius ratio for the Star tool.
    pub star_inner: f32,
    /// Turns for the Spiral tool.
    pub spiral_turns: f32,
    /// Corner radius for the Rectangle tool.
    pub rect_corner: f32,
    /// Number of pen clicks before a path auto-closes (0 = manual).
    pub pen_auto_close: u32,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            proof_scale: 0.0,
            autosave_minutes: 1,
            undo_depth: 48,
            snap_guides: true,
            snap_px: 6.0,
            rulers: true,
            show_artboard_bg: true,
            show_guides: true,
            export_quality: 92,
            export_scale: 1.0,
            polygon_sides: 6,
            star_points: 5,
            star_inner: 0.45,
            spiral_turns: 3.0,
            rect_corner: 0.0,
            pen_auto_close: 0,
        }
    }
}

impl Prefs {
    pub fn from_settings(s: &AppSettingsLite) -> Self {
        serde_json::from_value(s.extra.clone()).unwrap_or_default()
    }
    pub fn write_into(&self, s: &mut AppSettingsLite) {
        s.extra = serde_json::to_value(self).unwrap_or(serde_json::Value::Null);
    }
}

/// Non-document UI state.
pub struct CanvasState {
    pub tool: Tool,
    pub gesture: Gesture,
    pub pen_points: Vec<Point>,
    pub cursor_doc: Option<Point>,
    pub cursor_left: bool,
    /// Current fill and stroke applied to newly drawn objects.
    pub fill: crate::doc::PaintStyle,
    pub stroke: crate::doc::StrokePaint,
    /// Active vector brush (None = plain stroke).
    pub brush: Option<crate::doc::BrushStyle>,
    /// Show anchor points of the selected path.
    pub show_anchors: bool,
    /// Show the bounding box handles.
    pub show_bbox: bool,
    /// Current text style for the Type tool.
    pub text_style: solis_text::TextStyle,
    /// Text wrap width (0 = single line).
    pub text_max_width: f32,
    /// Revision bumped on every mutation; drives the proof cache.
    pub revision: u64,
    /// Last composite time.
    pub last_composite_ms: u64,
    /// Cached proof: (revision, scale, surface).
    pub proof: Option<(u64, f32, solis_image::Surface)>,
    /// Status-bar notice.
    pub notice: Option<(String, bool)>,
    pub notice_until_ms: u64,
    /// Fit the artboard on the next frame.
    pub fit_pending: bool,
    /// Path of a dropped file.
    pub dropped_file: Option<String>,
    /// Last snapped cursor position for the status bar.
    pub snap_hint: Option<String>,
    /// Drag copy: duplicate on Alt-drag.
    pub drag_copy: bool,
    /// Highlight of the hovered object.
    pub hover_id: Option<u64>,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            gesture: Gesture::None,
            pen_points: Vec::new(),
            cursor_doc: None,
            cursor_left: true,
            fill: crate::doc::PaintStyle::Solid(solis_color::Rgba8::new(60, 120, 220, 255)),
            stroke: crate::doc::StrokePaint::solid(solis_color::Rgba8::BLACK, 2.0),
            brush: None,
            show_anchors: true,
            show_bbox: true,
            text_style: solis_text::TextStyle::default(),
            text_max_width: 0.0,
            revision: 1,
            last_composite_ms: 0,
            proof: None,
            notice: None,
            notice_until_ms: 0,
            fit_pending: true,
            dropped_file: None,
            snap_hint: None,
            drag_copy: false,
            hover_id: None,
        }
    }
}

impl CanvasState {
    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn notify(&mut self, msg: impl Into<String>, ok: bool) {
        self.notice = Some((msg.into(), ok));
        self.notice_until_ms = now_ms() + 6000;
    }
    pub fn notice_visible(&self) -> Option<&(String, bool)> {
        if now_ms() < self.notice_until_ms {
            self.notice.as_ref()
        } else {
            None
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Build a `LiveShape` from a drag rectangle for the shape tools.
pub fn shape_from_drag(
    tool: Tool,
    start: Point,
    current: Point,
    prefs: &Prefs,
    constrain: bool,
) -> Option<LiveShape> {
    let mut end = current;
    if constrain {
        // Constrain to a square/circle for shapes, or 45° steps for lines.
        let dx = current.x - start.x;
        let dy = current.y - start.y;
        let m = dx.abs().max(dy.abs());
        end = Point::new(start.x + m.copysign(dx), start.y + m.copysign(dy));
    }
    let r = Rect::from_points(start, end);
    let c = r.center();
    match tool {
        Tool::Rect => Some(LiveShape::Rect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            corner: prefs.rect_corner,
        }),
        Tool::Ellipse => Some(LiveShape::Ellipse {
            cx: c.x,
            cy: c.y,
            rx: r.w * 0.5,
            ry: r.h * 0.5,
        }),
        Tool::Polygon => Some(LiveShape::Polygon {
            cx: c.x,
            cy: c.y,
            r: r.w.max(r.h) * 0.5,
            sides: prefs.polygon_sides.max(3),
            rotation: 0.0,
        }),
        Tool::Star => Some(LiveShape::Star {
            cx: c.x,
            cy: c.y,
            r_outer: r.w.max(r.h) * 0.5,
            r_inner: r.w.max(r.h) * 0.5 * prefs.star_inner.clamp(0.05, 0.95),
            points: prefs.star_points.max(3),
            rotation: 0.0,
        }),
        Tool::Line => Some(LiveShape::Line {
            x0: start.x,
            y0: start.y,
            x1: end.x,
            y1: end.y,
        }),
        Tool::Spiral => Some(LiveShape::Spiral {
            cx: c.x,
            cy: c.y,
            r: r.w.max(r.h) * 0.5,
            turns: prefs.spiral_turns.max(0.5),
        }),
        Tool::Arc => Some(LiveShape::Arc {
            cx: c.x,
            cy: c.y,
            rx: r.w * 0.5,
            ry: r.h * 0.5,
            start_deg: 180.0,
            sweep_deg: 180.0,
        }),
        _ => None,
    }
}

/// Snap a document-space point to guides and artboard edges.
pub fn snap_point(doc: &Document, p: Point, prefs: &Prefs, zoom: f32) -> (Point, Option<String>) {
    if !prefs.snap_guides {
        return (p, None);
    }
    let tol = prefs.snap_px / zoom.max(0.01);
    let ab = doc.artboard();
    let mut xs = vec![
        ab.offset_x,
        ab.offset_x + ab.width,
        ab.offset_x + ab.width * 0.5,
    ];
    let mut ys = vec![
        ab.offset_y,
        ab.offset_y + ab.height,
        ab.offset_y + ab.height * 0.5,
    ];
    xs.extend(doc.guides_x.iter().copied());
    ys.extend(doc.guides_y.iter().copied());
    let sx = crate::ops::snap(p.x, &xs, tol);
    let sy = crate::ops::snap(p.y, &ys, tol);
    let hint = if (sx - p.x).abs() > 1e-6 {
        Some(format!("snap x {:.0}", sx))
    } else if (sy - p.y).abs() > 1e-6 {
        Some(format!("snap y {:.0}", sy))
    } else {
        None
    };
    (Point::new(sx, sy), hint)
}

/// Offline help entries for the F2 user guide.
pub fn help_entries() -> Vec<solis_ui::help::HelpEntry> {
    use solis_ui::help::HelpEntry;
    let mut v = solis_ui::help::common_entries(APP_NAME);
    v.extend([
        HelpEntry::new(
            "Drawing shapes",
            "M Rectangle · L Ellipse · U Polygon · Shift+U Star · \\ Line · C Arc · Shift+S Spiral. \
             Drag on the canvas; hold Shift to constrain to a square/circle or a 45° angle. \
             Shapes stay live: adjust sides, points, corner radius and inner radius in the \
             Properties panel and the path re-bakes immediately. Use Object > Expand to turn a \
             live shape into an editable path.",
        )
        .with_shortcut("M / L / U / Shift+U"),
        HelpEntry::new(
            "Pen, pencil and paintbrush",
            "P Pen: click to add anchors, click the first anchor to close the path, or press Enter \
             to finish. N Pencil collects a freehand path. B Paintbrush draws a stroke that uses \
             the active vector brush (see the Brushes section). Press Esc to abandon the current path.",
        )
        .with_shortcut("P / N / B"),
        HelpEntry::new(
            "Selecting and transforming",
            "V Selection tool: click an object, drag to move, drag the handles to scale, or use \
             the rotate handle above the selection. Alt+drag duplicates. A Direct Selection edits \
             anchors. Drag a marquee to select several objects. Arrow keys nudge 1 unit, Shift+arrows \
             nudge 10. Object > Transform offers flip, rotate 90°, scale and move.",
        )
        .with_shortcut("V / A"),
        HelpEntry::new(
            "Pathfinder and path editing",
            "Object > Pathfinder: Unite, Minus Front, Intersect, Exclude and Divide combine the \
             selected objects with real boolean geometry (i_overlay). Object > Outline Stroke turns \
             a stroke into a filled outline; Object > Expand Brush bakes a brush stroke into geometry; \
             Object > Release Live Shape frees the shape parameters.",
        ),
        HelpEntry::new(
            "Vector brushes",
            "The Brushes section lists eight built-in vector brushes (Basic round, Calligraphy 45, \
             Ink brush, Dry brush, Chalk, Charcoal, Watercolor wash, Bristle). A brush replaces the \
             plain stroke with a ribbon, calligraphic nib or scattered stamps. Scatter is seeded, so \
             the same stroke always looks the same. Object > Expand Brush converts the result to \
             editable paths.",
        ),
        HelpEntry::new(
            "Gradients",
            "Fill or stroke can be a linear or radial gradient. Pick a gradient in the Properties \
             panel, then edit its stops: position, colour and alpha. On canvas the gradient runs from \
             the first to the last stop in document space; the SVG exporter writes matching \
             linearGradient/radialGradient definitions with userSpaceOnUse.",
        ),
        HelpEntry::new(
            "Text and text on path",
            "T Type tool: click to place a text object, then type in the Properties panel. Text \
             supports font family, size, bold/italic, alignment, tracking, line height, underline and \
             strikethrough. Select an object with Object > Text on Path to make the text follow its \
             outline. Text is stored as editable content plus a baked outline for export.",
        )
        .with_shortcut("T"),
        HelpEntry::new(
            "Export",
            "File > Export > SVG writes a clean SVG of the active artboard (gradients, dashes, caps, \
             joins and transforms preserved). Export > PDF writes a vector PDF with real cubic path \
             operators (gradients become their average solid colour). Export > PNG/JPEG/TIFF/WebP \
             rasterizes at the chosen scale and quality. File > Save writes the editable .solisvector \
             project.",
        ),
        HelpEntry::new(
            "Limitations of this build",
            "Known limits: no SVG import, no PSD/AI import, no live envelope warp or mesh gradients, \
             no pattern brushes, no symbols, no 3D, no ICC/CMYK colour management, and no plugins. \
             PDF export does not emit gradients or transparency groups. These are listed in \
             docs/limitations.md and in Extras > Known Limitations.",
        ),
    ]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Document;

    #[test]
    fn prefs_roundtrip_through_settings() {
        let mut s = AppSettingsLite::default();
        let p = Prefs {
            polygon_sides: 8,
            star_points: 7,
            ..Default::default()
        };
        p.write_into(&mut s);
        let back = Prefs::from_settings(&s);
        assert_eq!(back.polygon_sides, 8);
        assert_eq!(back.star_points, 7);
    }

    #[test]
    fn prefs_default_from_null_extra() {
        let s = AppSettingsLite::default();
        let p = Prefs::from_settings(&s);
        assert_eq!(p.polygon_sides, 6);
        assert_eq!(p.star_points, 5);
    }

    #[test]
    fn every_tool_has_a_distinct_icon_and_name() {
        let mut icons = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for t in Tool::ALL {
            assert!(icons.insert(t.icon().name), "duplicate icon for {:?}", t);
            assert!(names.insert(t.name()), "duplicate name for {:?}", t);
            assert!(
                solis_ui::icons::Icon::by_name(t.icon().name).is_some(),
                "tool {:?} points at an icon missing from the atlas",
                t
            );
        }
    }

    #[test]
    fn shape_from_drag_builds_each_live_shape() {
        let p = Prefs::default();
        let a = Point::new(10.0, 20.0);
        let b = Point::new(60.0, 80.0);
        assert!(matches!(
            shape_from_drag(Tool::Rect, a, b, &p, false),
            Some(LiveShape::Rect { .. })
        ));
        assert!(matches!(
            shape_from_drag(Tool::Ellipse, a, b, &p, false),
            Some(LiveShape::Ellipse { .. })
        ));
        assert!(matches!(
            shape_from_drag(Tool::Polygon, a, b, &p, false),
            Some(LiveShape::Polygon { .. })
        ));
        assert!(matches!(
            shape_from_drag(Tool::Star, a, b, &p, false),
            Some(LiveShape::Star { .. })
        ));
        assert!(matches!(
            shape_from_drag(Tool::Line, a, b, &p, false),
            Some(LiveShape::Line { .. })
        ));
        assert!(matches!(
            shape_from_drag(Tool::Spiral, a, b, &p, false),
            Some(LiveShape::Spiral { .. })
        ));
        assert!(matches!(
            shape_from_drag(Tool::Arc, a, b, &p, false),
            Some(LiveShape::Arc { .. })
        ));
        assert!(shape_from_drag(Tool::Select, a, b, &p, false).is_none());
    }

    #[test]
    fn constrain_makes_squares() {
        let p = Prefs::default();
        let a = Point::new(0.0, 0.0);
        let b = Point::new(30.0, 10.0);
        match shape_from_drag(Tool::Rect, a, b, &p, true) {
            Some(LiveShape::Rect { w, h, .. }) => assert!((w - h).abs() < 1e-3, "{w} {h}"),
            other => panic!("expected rect, got {other:?}"),
        }
    }

    #[test]
    fn star_inner_radius_respects_ratio() {
        let p = Prefs {
            star_inner: 0.5,
            star_points: 4,
            ..Default::default()
        };
        match shape_from_drag(
            Tool::Star,
            Point::new(0.0, 0.0),
            Point::new(100.0, 100.0),
            &p,
            false,
        ) {
            Some(LiveShape::Star {
                r_outer,
                r_inner,
                points,
                ..
            }) => {
                assert_eq!(points, 4);
                assert!(
                    (r_inner / r_outer - 0.5).abs() < 1e-3,
                    "{} {}",
                    r_inner,
                    r_outer
                );
            }
            other => panic!("expected star, got {other:?}"),
        }
    }

    #[test]
    fn snap_point_snaps_to_artboard_edge() {
        let doc = Document::new(100.0, 100.0);
        let p = Prefs::default();
        let (snapped, hint) = snap_point(&doc, Point::new(99.0, 40.0), &p, 1.0);
        assert_eq!(snapped.x, 100.0);
        assert!(hint.is_some());
    }

    #[test]
    fn snap_point_ignores_when_disabled() {
        let doc = Document::new(100.0, 100.0);
        let p = Prefs {
            snap_guides: false,
            ..Default::default()
        };
        let (snapped, hint) = snap_point(&doc, Point::new(99.0, 40.0), &p, 1.0);
        assert_eq!(snapped.x, 99.0);
        assert!(hint.is_none());
    }

    #[test]
    fn help_entries_have_content() {
        let entries = help_entries();
        assert!(entries.len() >= 8);
        assert!(entries.iter().all(|e| !e.body.trim().is_empty()));
    }

    #[test]
    fn touch_advances_revision() {
        let mut st = CanvasState::default();
        let r = st.revision;
        st.touch();
        assert_eq!(st.revision, r + 1);
    }

    #[test]
    fn notice_expires() {
        let mut st = CanvasState::default();
        st.notify("saved", true);
        assert!(st.notice_visible().is_some());
        st.notice_until_ms = 0;
        assert!(st.notice_visible().is_none());
    }
}
