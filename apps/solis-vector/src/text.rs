//! Text objects: lay out shaped text and bake it to vector outlines so the
//! illustration renders and exports identically without the font database.
//!
//! `solis_text::layout::layout_text` positions every glyph inside the line box
//! (`g.y` carries the per-line offset) and `run_to_path` converts font-unit
//! outlines into y-down document space. Because glyph ink sits above its
//! baseline, the baked path is translated so the ink of the first line starts at
//! y = 0; that gives `make_text_object` its documented top-left placement.

use crate::doc::{TextObject, VectorObject};
use solis_geom::{Affine, Path, Point};
use solis_text::{FontDatabase, TextStyle};

/// Shape `content` with `style` and convert every glyph to cubic outlines.
/// Returns `None` when the requested font family is not installed.
pub fn bake_outlines(
    fonts: &FontDatabase,
    content: &str,
    style: &TextStyle,
    max_width: f32,
) -> Option<Path> {
    let (font_data, face_index) = solis_text::render::resolve_font(fonts, style)?;
    let layout = solis_text::layout::layout_text(font_data, face_index, content, style, max_width);
    let mut out = Path::new();
    for run in &layout.runs {
        let p = solis_text::path_text::run_to_path(run, 0.25);
        out.subpaths.extend(p.subpaths);
    }
    if out.subpaths.is_empty() {
        return None;
    }
    // Sit the ink of the first line on y = 0 (the baseline itself is a little lower).
    let b = out.bounds();
    if b.y.is_finite() && b.y.abs() > 1e-4 {
        out = out.transformed(Affine::translate(0.0, -b.y));
    }
    Some(out)
}

/// Create a text object positioned with its top-left at `at`.
pub fn make_text_object(
    id: u64,
    fonts: Option<&FontDatabase>,
    content: &str,
    style: TextStyle,
    max_width: f32,
    at: Point,
) -> VectorObject {
    let text = TextObject {
        content: content.to_string(),
        style: style.clone(),
        max_width,
        on_path: None,
        start_offset: 0.0,
    };
    let path = fonts
        .and_then(|f| bake_outlines(f, content, &style, max_width))
        .unwrap_or_default();
    let mut obj = VectorObject::new(id, "Text", path);
    obj.text = Some(text);
    obj.transform = Affine::translate(at.x, at.y);
    obj.style.fill = crate::doc::PaintStyle::Solid(style.color);
    obj.style.stroke = crate::doc::StrokePaint::default();
    obj
}

/// Re-bake an object's outline after its text content or style changed.
pub fn rebake_text_object(obj: &mut VectorObject, fonts: Option<&FontDatabase>) {
    let Some(text) = obj.text.clone() else { return };
    if let Some(t) = &text.on_path {
        if let Some(p) =
            fonts.and_then(|f| bake_on_path(f, &text.content, &text.style, t, text.start_offset))
        {
            obj.path = p;
            obj.transform = Affine::IDENTITY;
        }
        return;
    }
    if let Some(p) =
        fonts.and_then(|f| bake_outlines(f, &text.content, &text.style, text.max_width))
    {
        obj.path = p;
    }
    obj.style.fill = crate::doc::PaintStyle::Solid(text.style.color);
    obj.style.fill_disabled = false;
}

/// Estimate a text object's bounds from its baked outline.
pub fn text_bounds(obj: &VectorObject) -> solis_geom::Rect {
    obj.bounds()
}

/// Create a text object that follows a path (text on path). Glyphs are baked
/// along the path with [`bake_on_path`] when fonts are available.
pub fn make_text_on_path(
    id: u64,
    fonts: Option<&FontDatabase>,
    content: &str,
    style: TextStyle,
    path: Path,
    start_offset: f32,
) -> VectorObject {
    let mut obj = make_text_object(id, fonts, content, style.clone(), 0.0, Point::new(0.0, 0.0));
    if let Some(t) = &mut obj.text {
        t.on_path = Some(path.clone());
        t.start_offset = start_offset;
    }
    obj.name = "Type on Path".into();
    if let Some(f) = fonts {
        if let Some(p) = bake_on_path(f, content, &style, &path, start_offset) {
            obj.path = p;
            obj.transform = Affine::IDENTITY;
        }
    }
    obj
}

/// Bake text-on-path outlines: position each shaped glyph along the path tangent.
///
/// The run is shaped once; for each glyph the glyph id and the transform returned
/// by `layout_on_path` are used to outline a single glyph and place it on the path.
pub fn bake_on_path(
    fonts: &FontDatabase,
    content: &str,
    style: &TextStyle,
    path: &Path,
    start_offset: f32,
) -> Option<Path> {
    let (font_data, face_index) = solis_text::render::resolve_font(fonts, style)?;
    let run = solis_text::layout::shape_line(
        font_data,
        face_index,
        content,
        style.size,
        style.letter_spacing,
    )?;
    let poly: Vec<Point> = path
        .flatten(0.5)
        .into_iter()
        .max_by(|a, b| a.len().cmp(&b.len()))?;
    let placed = solis_text::path_text::layout_on_path(&run, &poly, start_offset);
    let mut out = Path::new();
    for (glyph_id, m) in &placed {
        let one = solis_text::TextRun {
            font_data: run.font_data.clone(),
            face_index: run.face_index,
            units_per_em: run.units_per_em,
            size: run.size,
            glyphs: vec![solis_text::layout::PositionedGlyph {
                glyph_id: *glyph_id,
                x: 0.0,
                y: 0.0,
                advance: 0.0,
                cluster: 0,
            }],
            width: 0.0,
            height: run.height,
            ascent: run.ascent,
            descent: run.descent,
            line_height: run.line_height,
        };
        let p = solis_text::path_text::run_to_path(&one, 0.25).transformed(*m);
        out.subpaths.extend(p.subpaths);
    }
    if out.subpaths.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Text used when the Type tool is clicked without the user editing anything yet.
pub const DEFAULT_TEXT: &str = "Lorem ipsum";

/// Suggested font families for the picker, with the system database as the source.
pub fn family_list(fonts: Option<&FontDatabase>) -> Vec<String> {
    let mut fams = fonts.map(|f| f.families()).unwrap_or_default();
    fams.sort();
    fams.dedup();
    if fams.is_empty() {
        fams.push("Arial".into());
    }
    fams
}

#[cfg(test)]
mod tests {
    use super::*;
    use solis_color::Rgba8;

    fn db() -> Option<FontDatabase> {
        let f = FontDatabase::load_system();
        if f.is_empty() {
            None
        } else {
            Some(f)
        }
    }

    fn style() -> TextStyle {
        TextStyle {
            family: "Arial".into(),
            size: 48.0,
            color: Rgba8::BLACK,
            ..Default::default()
        }
    }

    #[test]
    fn default_text_is_not_empty() {
        assert!(!DEFAULT_TEXT.is_empty());
    }

    #[test]
    fn make_text_object_without_fonts_still_creates_an_object() {
        let obj = make_text_object(1, None, "Hello", style(), 0.0, Point::new(10.0, 20.0));
        assert!(obj.text.is_some());
        assert_eq!(obj.text.unwrap().content, "Hello");
        assert_eq!(obj.transform.e, 10.0);
        assert_eq!(obj.transform.f, 20.0);
    }

    #[test]
    fn rebake_updates_outline_when_fonts_available() {
        let Some(db) = db() else { return };
        let mut obj = make_text_object(1, Some(&db), "Solis", style(), 0.0, Point::new(0.0, 0.0));
        let before = obj.path.subpaths.len();
        assert!(before > 0, "glyphs baked");
        if let Some(t) = &mut obj.text {
            t.content = "Solis Vector".into();
        }
        rebake_text_object(&mut obj, Some(&db));
        assert!(
            obj.path.subpaths.len() > before,
            "longer text has more contours"
        );
    }

    #[test]
    fn bake_outlines_grows_with_text() {
        let Some(db) = db() else { return };
        let a = bake_outlines(&db, "i", &style(), 0.0).unwrap();
        let b = bake_outlines(&db, "iii", &style(), 0.0).unwrap();
        assert!(b.bounds().w > a.bounds().w);
        assert!(a.bounds().h > 0.0);
    }

    #[test]
    fn outlines_are_y_down_inside_the_line_box() {
        let Some(db) = db() else { return };
        let p = bake_outlines(&db, "H", &style(), 0.0).unwrap();
        let b = p.bounds();
        // Glyph outlines must sit at or below the baseline origin (positive y in
        // document space), never mirrored above it.
        assert!(b.y >= -1.0, "top of H is not above the line box: {b:?}");
        assert!(b.max_y() > 20.0, "H has real height: {b:?}");
    }

    #[test]
    fn text_bounds_match_baked_outline() {
        let Some(db) = db() else { return };
        let obj = make_text_object(1, Some(&db), "Hi", style(), 0.0, Point::new(5.0, 7.0));
        let b = text_bounds(&obj);
        assert!(b.w > 0.0 && b.h > 0.0, "{b:?}");
        assert!(b.x >= 4.0, "translated by 5: {}", b.x);
    }

    #[test]
    fn missing_font_family_returns_none() {
        let db = FontDatabase::empty();
        assert!(bake_outlines(&db, "x", &style(), 0.0).is_none());
    }

    #[test]
    fn wrapping_keeps_outlines_inside_max_width() {
        let Some(db) = db() else { return };
        let long = "The quick brown fox jumps over the lazy dog";
        let p = bake_outlines(&db, long, &style(), 120.0).unwrap();
        let b = p.bounds();
        assert!(b.w <= 160.0, "wrapped width {}", b.w);
        assert!(b.h > 48.0, "wrapped to multiple lines: {}", b.h);
    }

    #[test]
    fn family_list_is_never_empty() {
        let f = family_list(None);
        assert!(!f.is_empty());
        assert_eq!(f[0], "Arial");
    }

    #[test]
    fn text_on_path_places_glyphs_along_the_curve() {
        let Some(db) = db() else { return };
        let mut path = Path::new();
        let mut sp = solis_geom::SubPath::start(Point::new(0.0, 100.0));
        sp.line_to(Point::new(300.0, 100.0));
        path.subpaths.push(sp);
        let p = bake_on_path(&db, "Solis", &style(), &path, 0.0).unwrap();
        let b = p.bounds();
        // Glyphs sit on the line at y=100, extending upward by roughly the cap height.
        assert!(b.x >= -2.0 && b.max_x() <= 320.0, "x {b:?}");
        assert!(b.y < 100.0 && b.max_y() > 60.0, "y {b:?}");
    }

    #[test]
    fn make_text_on_path_records_path() {
        let mut path = Path::new();
        let mut sp = solis_geom::SubPath::start(Point::new(0.0, 0.0));
        sp.line_to(Point::new(100.0, 0.0));
        path.subpaths.push(sp);
        let obj = make_text_on_path(1, None, "Hi", style(), path.clone(), 5.0);
        let t = obj.text.unwrap();
        assert!(t.on_path.is_some());
        assert_eq!(t.start_offset, 5.0);
    }
}
