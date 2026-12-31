//! Text layout: line breaking, alignment, letter spacing, shaping via rustybuzz.
//!
//! Produces a list of positioned glyphs ready for rasterization or path extraction.

use solis_geom::{Point, Rect};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TextStyle {
    pub family: String,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub color: solis_color::Rgba8,
    pub align: TextAlign,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub tracking: f32,
    pub underline: bool,
    pub strikethrough: bool,
    pub baseline_shift: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            family: "Arial".into(),
            size: 32.0,
            bold: false,
            italic: false,
            color: solis_color::Rgba8::BLACK,
            align: TextAlign::Left,
            line_height: 1.2,
            letter_spacing: 0.0,
            tracking: 0.0,
            underline: false,
            strikethrough: false,
            baseline_shift: 0.0,
        }
    }
}

/// A single shaped glyph positioned in text-local coordinates.
#[derive(Debug, Clone, Copy)]
pub struct PositionedGlyph {
    pub glyph_id: u16,
    pub x: f32,
    pub y: f32,
    pub advance: f32,
    pub cluster: u32,
}

/// A shaped run of text using one font face.
///
/// Positions and metrics are in pixels (the requested text size); `units_per_em`
/// stays in font units so raw glyph outlines can be scaled by `size / units_per_em`.
#[derive(Debug, Clone)]
pub struct TextRun {
    pub font_data: Arc<Vec<u8>>,
    pub face_index: u32,
    /// Font units per em, for scaling raw outlines.
    pub units_per_em: f32,
    /// Rendered size in pixels.
    pub size: f32,
    pub glyphs: Vec<PositionedGlyph>,
    pub width: f32,
    pub height: f32,
    pub ascent: f32,
    pub descent: f32,
    pub line_height: f32,
}

/// Result of laying out possibly-multiline text.
pub struct TextLayout {
    pub runs: Vec<TextRun>,
    pub bounds: Rect,
    pub line_count: usize,
}

/// Shape a single line using rustybuzz (supports ligatures, kerning, bidi basics).
pub fn shape_line(
    font_data: Arc<Vec<u8>>,
    face_index: u32,
    text: &str,
    size: f32,
    letter_spacing: f32,
) -> Option<TextRun> {
    let face = rustybuzz::Face::from_slice(&font_data, face_index)?;
    let upem = face.units_per_em() as f32;
    let mut buffer = rustybuzz::UnicodeBuffer::new();
    buffer.push_str(text);
    let output = rustybuzz::shape(&face, &[], buffer);
    let infos = output.glyph_infos();
    let positions = output.glyph_positions();
    let scale = size / upem;
    let mut glyphs = Vec::with_capacity(infos.len());
    let mut x = 0.0f32;
    let mut max_y = 0.0f32;
    let mut min_y = 0.0f32;
    for (info, pos) in infos.iter().zip(positions.iter()) {
        let advance = pos.x_advance as f32 * scale + letter_spacing;
        glyphs.push(PositionedGlyph {
            glyph_id: info.glyph_id as u16,
            x: x + pos.x_offset as f32 * scale,
            y: pos.y_offset as f32 * scale,
            advance,
            cluster: info.cluster,
        });
        x += advance;
        max_y = max_y.max(pos.y_offset as f32 * scale);
        min_y = min_y.min(pos.y_offset as f32 * scale);
    }
    let ascent = face.ascender() as f32 * scale;
    let descent = face.descender() as f32 * scale;
    Some(TextRun {
        font_data,
        face_index,
        units_per_em: upem,
        size,
        glyphs,
        width: x,
        height: max_y - min_y + (ascent - descent),
        ascent,
        descent,
        line_height: (ascent - descent) * 1.0,
    })
}

/// Lay out text with word wrapping within `max_width` (0 = no wrapping).
pub fn layout_text(
    font_data: Arc<Vec<u8>>,
    face_index: u32,
    text: &str,
    style: &TextStyle,
    max_width: f32,
) -> TextLayout {
    let mut lines: Vec<String> = Vec::new();
    for para in text.split('\n') {
        if max_width <= 0.0 {
            lines.push(para.to_string());
            continue;
        }
        let mut current = String::new();
        for word in para.split(' ') {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            let w = shape_line(
                font_data.clone(),
                face_index,
                &candidate,
                style.size,
                style.letter_spacing,
            )
            .map(|r| r.width)
            .unwrap_or(0.0);
            if w <= max_width || current.is_empty() {
                current = candidate;
            } else {
                lines.push(current.clone());
                current = word.to_string();
            }
        }
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    let line_step = style.size * style.line_height.max(0.1);
    let mut runs = Vec::new();
    let mut max_line_w = 0.0f32;
    for (i, line) in lines.iter().enumerate() {
        if let Some(mut run) = shape_line(
            font_data.clone(),
            face_index,
            line,
            style.size,
            style.letter_spacing,
        ) {
            let dx = match style.align {
                TextAlign::Left | TextAlign::Justify => 0.0,
                TextAlign::Center => (max_width - run.width) / 2.0,
                TextAlign::Right => max_width - run.width,
            };
            let dy = i as f32 * line_step + style.baseline_shift;
            for g in run.glyphs.iter_mut() {
                g.x += dx;
                g.y += dy;
            }
            max_line_w = max_line_w.max(run.width);
            runs.push(run);
        }
    }
    let height = lines.len() as f32 * line_step;
    let width = if max_width > 0.0 {
        max_width
    } else {
        max_line_w
    };
    TextLayout {
        runs,
        bounds: Rect::new(0.0, 0.0, width, height),
        line_count: lines.len(),
    }
}

/// Measure a single line's width without rasterizing.
pub fn measure_line(
    font_data: Arc<Vec<u8>>,
    face_index: u32,
    text: &str,
    size: f32,
    letter_spacing: f32,
) -> f32 {
    shape_line(font_data, face_index, text, size, letter_spacing)
        .map(|r| r.width)
        .unwrap_or(0.0)
}

/// Advance position along a polyline for text-on-path, returning position + tangent angle.
pub fn path_position(points: &[Point], distance: f32) -> Option<(Point, f32)> {
    if points.len() < 2 {
        return None;
    }
    let mut remaining = distance.max(0.0);
    for w in points.windows(2) {
        let seg = w[1].dist(w[0]);
        if seg <= 1e-6 {
            continue;
        }
        if remaining <= seg {
            let t = remaining / seg;
            let p = w[0].lerp(w[1], t);
            let d = w[1].sub(w[0]);
            return Some((p, d.y.atan2(d.x)));
        }
        remaining -= seg;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn any_font() -> Option<(Arc<Vec<u8>>, u32)> {
        let db = fontdb::Database::new();
        let _ = db;
        let mut d = fontdb::Database::new();
        d.load_system_fonts();
        let id = d.query(&fontdb::Query {
            families: &[fontdb::Family::SansSerif],
            ..Default::default()
        })?;
        d.with_face_data(id, |data, idx| (Arc::new(data.to_vec()), idx))
    }

    #[test]
    fn shape_produces_glyphs() {
        if let Some((data, idx)) = any_font() {
            let run = shape_line(data, idx, "Hello", 32.0, 0.0).unwrap();
            assert_eq!(run.glyphs.len(), 5);
            assert!(run.width > 20.0);
        }
    }

    #[test]
    fn path_position_midpoint() {
        let pts = vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)];
        let (p, ang) = path_position(&pts, 5.0).unwrap();
        assert!((p.x - 5.0).abs() < 1e-4 && ang.abs() < 1e-4);
    }
}
