//! Zoomable, pannable document canvas that displays a `solis_image::Surface` as a texture.
//!
//! The canvas owns the view transform (zoom + pan) and converts between screen and
//! document coordinates so tools can work in document space.

use egui::{Color32, Pos2, Rect, Sense, TextureHandle, TextureOptions, Vec2};
use solis_image::Surface;

pub struct CanvasView {
    pub zoom: f32,
    pub pan: Vec2,
    /// Checkerboard behind transparent pixels.
    pub checkerboard: bool,
    /// Nearest-neighbor magnification above this zoom (pixel art / crisp inspection).
    pub pixelated_above: f32,
    texture: Option<TextureHandle>,
    uploaded_revision: u64,
    last_size: (u32, u32),
    last_rect: Rect,
}

impl Default for CanvasView {
    fn default() -> Self {
        Self::new()
    }
}

impl CanvasView {
    pub fn new() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            checkerboard: true,
            pixelated_above: 4.0,
            texture: None,
            uploaded_revision: u64::MAX,
            last_size: (0, 0),
            last_rect: Rect::NOTHING,
        }
    }

    /// Upload a surface to the GPU if its revision changed.
    pub fn sync(&mut self, ctx: &egui::Context, surface: &Surface, revision: u64) {
        if self.texture.is_none()
            || self.uploaded_revision != revision
            || self.last_size != (surface.width, surface.height)
        {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [surface.width as usize, surface.height as usize],
                &surface.data,
            );
            let opts = TextureOptions {
                magnification: egui::TextureFilter::Nearest,
                minification: egui::TextureFilter::Linear,
                ..Default::default()
            };
            self.texture = Some(ctx.load_texture("solis-canvas", image, opts));
            self.uploaded_revision = revision;
            self.last_size = (surface.width, surface.height);
        }
    }

    pub fn texture_id(&self) -> Option<egui::TextureId> {
        self.texture.as_ref().map(|t| t.id())
    }

    pub fn fit(&mut self, viewport: Rect, doc_w: u32, doc_h: u32) {
        let sx = (viewport.width() - 32.0) / doc_w.max(1) as f32;
        let sy = (viewport.height() - 32.0) / doc_h.max(1) as f32;
        self.zoom = sx.min(sy).clamp(0.02, 64.0);
        self.pan = Vec2::ZERO;
    }

    /// Convert a screen point to document pixel coordinates.
    pub fn screen_to_doc(&self, screen: Pos2, viewport: Rect, doc_w: u32, doc_h: u32) -> Pos2 {
        let doc_center = viewport.center() + self.pan;
        let top_left =
            doc_center - Vec2::new(doc_w as f32 * self.zoom, doc_h as f32 * self.zoom) * 0.5;
        let local = (screen - top_left) / self.zoom;
        Pos2::new(local.x, local.y)
    }

    /// Convert document pixel coordinates to a screen point.
    pub fn doc_to_screen(&self, doc: Pos2, viewport: Rect, doc_w: u32, doc_h: u32) -> Pos2 {
        let doc_center = viewport.center() + self.pan;
        let top_left =
            doc_center - Vec2::new(doc_w as f32 * self.zoom, doc_h as f32 * self.zoom) * 0.5;
        Pos2::new(
            top_left.x + doc.x * self.zoom,
            top_left.y + doc.y * self.zoom,
        )
    }

    /// Draw the canvas. Handles wheel zoom (Ctrl+wheel or plain wheel), middle/space drag pan.
    /// Returns the document-space pointer position if hovered.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        surface: &Surface,
        revision: u64,
        bg: Color32,
    ) -> Option<Pos2> {
        self.show_with_response(ui, surface, revision, bg).1
    }

    /// Like [`Self::show`] but also returns the interaction response so tools can
    /// implement dragging in document space.
    pub fn show_with_response(
        &mut self,
        ui: &mut egui::Ui,
        surface: &Surface,
        revision: u64,
        bg: Color32,
    ) -> (egui::Response, Option<Pos2>) {
        let ctx = ui.ctx().clone();
        self.sync(&ctx, surface, revision);
        let available = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, bg);

        // Zoom with wheel
        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            let zoom_delta = ui.input(|i| i.zoom_delta());
            let mut z = self.zoom;
            if zoom_delta != 1.0 {
                z *= zoom_delta;
            } else if scroll != 0.0 {
                z *= (scroll * 0.0015).exp();
            }
            if (z - self.zoom).abs() > 1e-6 {
                // Zoom around the cursor
                if let Some(ptr) = response.hover_pos() {
                    let before = self.screen_to_doc(ptr, rect, surface.width, surface.height);
                    self.zoom = z.clamp(0.02, 64.0);
                    let after = self.screen_to_doc(ptr, rect, surface.width, surface.height);
                    // Adjust pan so `before` stays under the cursor.
                    self.pan += (after - before) * self.zoom * Vec2::new(1.0, 1.0);
                } else {
                    self.zoom = z.clamp(0.02, 64.0);
                }
            }
        }

        // Pan with drag (middle button, or primary drag when Space held)
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        let middle = ui.input(|i| i.pointer.middle_down());
        if response.dragged() && (space || middle) {
            self.pan += response.drag_delta();
        }

        let w = surface.width as f32 * self.zoom;
        let h = surface.height as f32 * self.zoom;
        let doc_rect = Rect::from_center_size(rect.center() + self.pan, Vec2::new(w, h));

        // Drop shadow + checkerboard
        painter.rect_filled(doc_rect.expand(4.0), 2.0, Color32::from_black_alpha(90));
        if self.checkerboard {
            draw_checkerboard(&painter, doc_rect, 12.0, self.zoom);
        }
        if let Some(tex) = self.texture_id() {
            painter.image(
                tex,
                doc_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        painter.rect_stroke(
            doc_rect,
            0.0,
            egui::Stroke::new(1.0, Color32::from_white_alpha(60)),
            egui::StrokeKind::Outside,
        );

        // Document-space pointer
        let doc_ptr = response
            .hover_pos()
            .map(|p| self.screen_to_doc(p, rect, surface.width, surface.height));
        self.last_rect = rect;
        (response, doc_ptr)
    }

    /// Screen rectangle occupied by the last drawn canvas viewport.
    pub fn viewport_rect(&self) -> Rect {
        self.last_rect
    }

    /// Draw a document-space overlay (selection marquee, brush cursor, guides) using
    /// the canvas transform.
    pub fn overlay<'a>(
        &'a self,
        painter: &'a egui::Painter,
        doc_w: u32,
        doc_h: u32,
    ) -> OverlayPainter<'a> {
        OverlayPainter {
            canvas: self,
            painter,
            doc_w,
            doc_h,
        }
    }
}

/// Paints shapes in document coordinates on top of the canvas.
pub struct OverlayPainter<'a> {
    canvas: &'a CanvasView,
    painter: &'a egui::Painter,
    doc_w: u32,
    doc_h: u32,
}

impl OverlayPainter<'_> {
    pub fn to_screen(&self, x: f32, y: f32) -> Pos2 {
        self.canvas.doc_to_screen(
            Pos2::new(x, y),
            self.canvas.last_rect,
            self.doc_w,
            self.doc_h,
        )
    }

    /// Dashed "marching ants" rectangle (selection marquee).
    pub fn dashed_rect(&self, x: f32, y: f32, w: f32, h: f32) {
        let a = self.to_screen(x, y);
        let b = self.to_screen(x + w, y + h);
        let rect = Rect::from_min_max(a, b);
        self.painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, Color32::WHITE),
            egui::StrokeKind::Inside,
        );
        self.painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, Color32::from_black_alpha(160)),
            egui::StrokeKind::Outside,
        );
    }

    /// Brush-size circle cursor.
    pub fn brush_circle(&self, x: f32, y: f32, radius_doc: f32, color: Color32) {
        let c = self.to_screen(x, y);
        let r = (radius_doc * self.canvas.zoom).clamp(1.0, 4000.0);
        self.painter
            .circle_stroke(c, r, egui::Stroke::new(1.0, color));
        self.painter.circle_stroke(
            c,
            r + 1.0,
            egui::Stroke::new(1.0, Color32::from_black_alpha(120)),
        );
    }

    /// Straight line (gradient handle, guide).
    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, color: Color32) {
        self.painter.line_segment(
            [self.to_screen(x0, y0), self.to_screen(x1, y1)],
            egui::Stroke::new(1.5, color),
        );
    }

    /// Small square handle at a document position.
    pub fn handle(&self, x: f32, y: f32, color: Color32) {
        let p = self.to_screen(x, y);
        let r = Rect::from_center_size(p, Vec2::splat(7.0));
        self.painter.rect_filled(r, 1.0, color);
        self.painter.rect_stroke(
            r,
            1.0,
            egui::Stroke::new(1.0, Color32::BLACK),
            egui::StrokeKind::Inside,
        );
    }
}

fn draw_checkerboard(painter: &egui::Painter, rect: Rect, cell: f32, zoom: f32) {
    let cell = (cell * zoom).clamp(4.0, 24.0);
    let cols = (rect.width() / cell).ceil() as i32;
    let rows = (rect.height() / cell).ceil() as i32;
    let c1 = Color32::from_rgb(70, 70, 74);
    let c2 = Color32::from_rgb(54, 54, 58);
    let max_cells = 4000;
    if cols * rows > max_cells {
        painter.rect_filled(rect, 0.0, c2);
        return;
    }
    for r in 0..rows {
        for c in 0..cols {
            let color = if (r + c) % 2 == 0 { c1 } else { c2 };
            let min = rect.min + Vec2::new(c as f32 * cell, r as f32 * cell);
            let cell_rect = Rect::from_min_size(min, Vec2::splat(cell)).intersect(rect);
            painter.rect_filled(cell_rect, 0.0, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_doc_roundtrip() {
        let c = CanvasView::new();
        let viewport = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(800.0, 600.0));
        let doc = Pos2::new(123.0, 77.0);
        let screen = c.doc_to_screen(doc, viewport, 640, 480);
        let back = c.screen_to_doc(screen, viewport, 640, 480);
        assert!((back.x - doc.x).abs() < 1e-3 && (back.y - doc.y).abs() < 1e-3);
    }

    #[test]
    fn fit_scales_small_image_up_and_large_down() {
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let mut c = CanvasView::new();
        c.fit(viewport, 4000, 3000);
        assert!(c.zoom < 1.0);
        c.fit(viewport, 40, 30);
        assert!(c.zoom > 1.0);
    }
}
