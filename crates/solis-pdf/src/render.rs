//! Page rasterization with `hayro` (pure Rust, CPU only, no GPU required).

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
use solis_core::{Result, SolisError};
use std::path::Path;

/// Render page `page_index` (0-based) at `scale` (1.0 = 72 DPI) into an RGBA surface.
pub fn render_page(path: &Path, page_index: usize, scale: f32) -> Result<solis_image::Surface> {
    let bytes = std::fs::read(path).map_err(|e| solis_core::error::io_err(path, e))?;
    render_bytes(&bytes, page_index, scale)
}

pub fn render_bytes(bytes: &[u8], page_index: usize, scale: f32) -> Result<solis_image::Surface> {
    let pdf =
        Pdf::new(bytes.to_vec()).map_err(|e| SolisError::invalid(format!("pdf load: {e:?}")))?;
    let pages = pdf.pages();
    let page = pages
        .get(page_index)
        .ok_or_else(|| SolisError::invalid(format!("page {} out of range", page_index)))?;
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let scale = scale.clamp(0.05, 16.0);
    let pixmap_settings = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    let rendered = render(page, &cache, &interp, &render_settings, &pixmap_settings);
    let w = rendered.width() as u32;
    let h = rendered.height() as u32;
    let rgba = rendered.take_rgba8(ImageAlphaType::Alpha);
    Ok(solis_image::Surface::from_rgba(w, h, rgba))
}

/// Render page `page_index` into a surface resized to `max_dim` on the long edge.
pub fn render_page_to_surface(
    path: &Path,
    page_index: usize,
    max_dim: u32,
) -> Result<solis_image::Surface> {
    let bytes = std::fs::read(path).map_err(|e| solis_core::error::io_err(path, e))?;
    let pdf =
        Pdf::new(bytes.clone()).map_err(|e| SolisError::invalid(format!("pdf load: {e:?}")))?;
    let pages = pdf.pages();
    let page = pages
        .get(page_index)
        .ok_or_else(|| SolisError::invalid(format!("page {} out of range", page_index)))?;
    let (pw, ph) = page.render_dimensions();
    let scale = (max_dim as f32 / pw.max(ph).max(1.0)).clamp(0.05, 16.0);
    drop(pdf);
    render_bytes(&bytes, page_index, scale)
}

/// Number of pages in a PDF.
pub fn page_count(path: &Path) -> Result<usize> {
    let doc = super::load_document(path)?;
    Ok(doc.get_pages().len())
}

/// Page dimensions in points for each page (width, height), in page order.
pub fn page_sizes(path: &Path) -> Result<Vec<(f32, f32)>> {
    let bytes = std::fs::read(path).map_err(|e| solis_core::error::io_err(path, e))?;
    let pdf = Pdf::new(bytes).map_err(|e| SolisError::invalid(format!("pdf load: {e:?}")))?;
    Ok(pdf.pages().iter().map(|p| p.render_dimensions()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_generated_pdf() {
        let mut b = crate::build::PdfBuilder::new(200.0, 100.0);
        b.text(
            20.0,
            50.0,
            24.0,
            crate::build::PdfFont::Helvetica,
            "Solis PDF",
        );
        let bytes = b.finish();
        let s = render_bytes(&bytes, 0, 1.0).unwrap();
        assert_eq!(s.width, 200);
        assert_eq!(s.height, 100);
        let dark = s
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] < 128)
            .count();
        assert!(dark > 20, "expected rendered text pixels, got {dark}");
    }

    #[test]
    fn page_count_of_generated() {
        let mut b = crate::build::PdfBuilder::new(100.0, 100.0);
        b.text(10.0, 50.0, 12.0, crate::build::PdfFont::Courier, "one");
        b.new_page(100.0, 100.0);
        b.text(10.0, 50.0, 12.0, crate::build::PdfFont::Courier, "two");
        let bytes = b.finish();
        let dir = std::env::temp_dir().join(format!("solis-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("two.pdf");
        std::fs::write(&p, &bytes).unwrap();
        assert_eq!(page_count(&p).unwrap(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
