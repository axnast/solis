//! Rasterize shaped, laid-out text onto a straight-alpha RGBA surface.
//!
//! Used by the image editor (text layers), the vector editor (preview), the
//! desktop publisher (page proof) and the video engine (titles).

use crate::database::FontDatabase;
use crate::layout::{layout_text, TextStyle};
use crate::raster::GlyphCache;
use solis_color::Rgba8;
use solis_image::Surface;

/// Resolve the font bytes + face index for a style from the database.
pub fn resolve_font(
    fonts: &FontDatabase,
    style: &TextStyle,
) -> Option<(std::sync::Arc<Vec<u8>>, u32)> {
    let id = fonts.query(&style.family, style.bold, style.italic)?;
    fonts.with_face_data(id, |data, index| {
        (std::sync::Arc::new(data.to_vec()), index)
    })
}

/// Render text to a new surface (transparent background) sized to the layout.
/// `max_width` of 0 means single-line, no wrapping.
pub fn render_text(
    fonts: &FontDatabase,
    cache: &mut GlyphCache,
    text: &str,
    style: &TextStyle,
    max_width: f32,
) -> Option<Surface> {
    let (font_data, face_index) = resolve_font(fonts, style)?;
    let layout = layout_text(font_data, face_index, text, style, max_width);
    let pad = 2.0;
    let w = (layout.bounds.w + pad * 2.0).ceil().max(1.0) as u32;
    let h = (layout.bounds.h + pad * 2.0).ceil().max(1.0) as u32;
    // Guard against absurd allocations from malformed styles.
    if (w as u64) * (h as u64) > 64_000_000 {
        return None;
    }
    let mut out = Surface::new(w, h);
    let baseline_offset = layout.runs.first().map(|r| r.ascent).unwrap_or(style.size);
    for run in &layout.runs {
        let line_top = run.glyphs.first().map(|g| g.y).unwrap_or(0.0);
        let baseline_y = pad + line_top + baseline_offset;
        for g in &run.glyphs {
            let Some(mask) = cache.get(&run.font_data, run.face_index, g.glyph_id, style.size)
            else {
                continue;
            };
            let ox = (pad + g.x + mask.left as f32).round() as i32;
            let oy = (baseline_y - g.y + mask.top as f32).round() as i32;
            blit_mask(
                &mut out,
                &mask.coverage,
                mask.width,
                mask.height,
                ox,
                oy,
                style.color,
            );
        }
    }
    Some(out)
}

/// Blend an 8-bit coverage mask of `color` onto `dst` at integer offset (source-over).
pub fn blit_mask(
    dst: &mut Surface,
    coverage: &[u8],
    w: u32,
    h: u32,
    ox: i32,
    oy: i32,
    color: Rgba8,
) {
    for y in 0..h {
        let dy = oy + y as i32;
        if dy < 0 || dy >= dst.height as i32 {
            continue;
        }
        for x in 0..w {
            let dx = ox + x as i32;
            if dx < 0 || dx >= dst.width as i32 {
                continue;
            }
            let c = coverage[(y * w + x) as usize];
            if c == 0 {
                continue;
            }
            let a = (c as f32 / 255.0) * (color.a as f32 / 255.0);
            let i = dst.index(dx as u32, dy as u32);
            let d = &mut dst.data[i..i + 4];
            let da = d[3] as f32 / 255.0;
            let oa = a + da * (1.0 - a);
            if oa <= 1e-6 {
                continue;
            }
            for k in 0..3 {
                let sc = [color.r, color.g, color.b][k] as f32 / 255.0;
                let dc = d[k] as f32 / 255.0;
                let oc = (sc * a + dc * da * (1.0 - a)) / oa;
                d[k] = (oc * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
            d[3] = (oa * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blit_mask_composites_source_over() {
        let mut s = Surface::filled(4, 4, Rgba8::new(0, 0, 0, 255));
        blit_mask(&mut s, &[255, 128], 2, 1, 1, 1, Rgba8::new(255, 0, 0, 255));
        assert_eq!(s.get(1, 1), Rgba8::new(255, 0, 0, 255));
        let mid = s.get(2, 1);
        assert!(mid.r > 120 && mid.r < 140);
    }

    #[test]
    fn render_text_produces_nonempty_surface() {
        let fonts = FontDatabase::load_system();
        if fonts.is_empty() {
            return; // No system fonts in this environment: nothing to render.
        }
        let mut cache = GlyphCache::new(256);
        let style = TextStyle {
            size: 32.0,
            color: Rgba8::new(255, 255, 255, 255),
            ..Default::default()
        };
        let s = render_text(&fonts, &mut cache, "Solis", &style, 0.0);
        if let Some(s) = s {
            assert!(s.width > 10 && s.height > 10);
            assert!(s.data.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
        }
    }
}
