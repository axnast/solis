//! The centre canvas: proof display with zoom/pan, before/after split, and the
//! interactive crop overlay.
//!
//! This is a self-contained egui widget (it owns its view transform) so the app
//! struct does not have to hand-roll one per module. All state transitions that can
//! be tested are in `develop::drag_crop`.

use crate::develop::{drag_crop, Crop, CropHandle, CROP_ASPECTS};
use egui::{Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

/// Pan / zoom state and drawing for the centre image.
pub struct CanvasState {
    pub zoom: f32,
    pub pan: Vec2,
    pub fit_pending: bool,
    /// Crop interaction is active (overlay shown, handles draggable).
    pub cropping: bool,
    drag: Option<CropHandle>,
    drag_start: Crop,
    drag_origin: Pos2,
    pub split_position: f32,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self::new()
    }
}

impl CanvasState {
    pub fn new() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            fit_pending: true,
            cropping: false,
            drag: None,
            drag_start: Crop::default(),
            drag_origin: Pos2::ZERO,
            split_position: 0.5,
        }
    }

    pub fn request_fit(&mut self) {
        self.fit_pending = true;
    }

    /// Fit `img_w × img_h` inside `viewport` (leaving a margin).
    pub fn fit(&mut self, viewport: Rect, img_w: u32, img_h: u32) {
        let sx = (viewport.width() - 48.0) / img_w.max(1) as f32;
        let sy = (viewport.height() - 48.0) / img_h.max(1) as f32;
        self.zoom = sx.min(sy).clamp(0.02, 32.0);
        self.pan = Vec2::ZERO;
    }

    /// Document rect on screen for the given viewport.
    pub fn doc_rect(&self, viewport: Rect, img_w: u32, img_h: u32) -> Rect {
        let size = Vec2::new(img_w.max(1) as f32, img_h.max(1) as f32) * self.zoom;
        Rect::from_center_size(viewport.center() + self.pan, size)
    }

    pub fn screen_to_norm(&self, screen: Pos2, doc: Rect) -> Pos2 {
        Pos2::new(
            ((screen.x - doc.left()) / doc.width().max(1.0)).clamp(0.0, 1.0),
            ((screen.y - doc.top()) / doc.height().max(1.0)).clamp(0.0, 1.0),
        )
    }

    pub fn norm_to_screen(&self, nx: f32, ny: f32, doc: Rect) -> Pos2 {
        Pos2::new(doc.left() + nx * doc.width(), doc.top() + ny * doc.height())
    }
}

/// What the canvas reports back to the app for one frame.
#[derive(Debug, Default, Clone)]
pub struct CanvasOutput {
    /// New crop applied this frame (if any).
    pub crop_changed: Option<Crop>,
    /// True when the user started/finished a drag (for undo checkpoints).
    pub drag_started: bool,
    pub drag_finished: bool,
    /// Left/right click in normalised image coordinates.
    pub clicked: Option<Pos2>,
    /// True if the pointer is over the image.
    pub hovered: bool,
}

/// Draw the developed proof (and the original, in split/before mode) and handle
/// zoom, pan and crop.
#[allow(clippy::too_many_arguments)]
pub fn show_canvas(
    ui: &mut egui::Ui,
    state: &mut CanvasState,
    before_tex: Option<egui::TextureId>,
    after_tex: Option<egui::TextureId>,
    img_w: u32,
    img_h: u32,
    view: crate::app::ViewMode,
    crop: Crop,
    loading: bool,
    bg: Color32,
) -> (egui::Response, CanvasOutput) {
    let mut out = CanvasOutput::default();
    let available = ui.available_size();
    let (rect, response) = ui.allocate_exact_size(available, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, bg);

    if state.fit_pending {
        state.fit(rect, img_w, img_h);
        state.fit_pending = false;
    }

    // Wheel zoom (anchored at the pointer).
    if response.hovered() {
        let (scroll, zoom_delta) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let mut new_zoom = state.zoom;
        if (zoom_delta - 1.0).abs() > 1e-6 {
            new_zoom *= zoom_delta;
        } else if scroll.abs() > 0.0 {
            new_zoom *= (scroll * 0.0018).exp();
        }
        let new_zoom = new_zoom.clamp(0.02, 32.0);
        if (new_zoom - state.zoom).abs() > 1e-6 {
            if let Some(ptr) = response.hover_pos() {
                let before = state.screen_to_norm(ptr, state.doc_rect(rect, img_w, img_h));
                state.zoom = new_zoom;
                let after = state.screen_to_norm(ptr, state.doc_rect(rect, img_w, img_h));
                state.pan += Vec2::new(
                    (after.x - before.x) * img_w as f32,
                    (after.y - before.y) * img_h as f32,
                ) * state.zoom;
            } else {
                state.zoom = new_zoom;
            }
        }
    }

    let doc = state.doc_rect(rect, img_w, img_h);
    painter.rect_filled(doc.expand(3.0), 2.0, Color32::from_black_alpha(120));

    // Pan (middle mouse or space+drag) only when not cropping.
    let space = ui.input(|i| i.key_down(egui::Key::Space));
    let middle = ui.input(|i| i.pointer.middle_down());
    if response.dragged() && (space || middle) && !state.cropping {
        state.pan += response.drag_delta();
    }

    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    match view {
        crate::app::ViewMode::After => {
            if let Some(tex) = after_tex {
                painter.image(tex, doc, uv, Color32::WHITE);
            }
        }
        crate::app::ViewMode::Before => {
            if let Some(tex) = before_tex.or(after_tex) {
                painter.image(tex, doc, uv, Color32::WHITE);
            }
        }
        crate::app::ViewMode::Split => {
            let split_x = doc.left() + doc.width() * state.split_position.clamp(0.05, 0.95);
            if let Some(tex) = before_tex.or(after_tex) {
                let left = Rect::from_min_max(doc.min, Pos2::new(split_x, doc.bottom()));
                painter.image(
                    tex,
                    left,
                    Rect::from_min_max(uv.min, Pos2::new(state.split_position, 1.0)),
                    Color32::WHITE,
                );
            }
            if let Some(tex) = after_tex {
                let right = Rect::from_min_max(Pos2::new(split_x, doc.top()), doc.max);
                painter.image(
                    tex,
                    right,
                    Rect::from_min_max(Pos2::new(state.split_position, 0.0), uv.max),
                    Color32::WHITE,
                );
            }
            painter.line_segment(
                [
                    Pos2::new(split_x, doc.top()),
                    Pos2::new(split_x, doc.bottom()),
                ],
                Stroke::new(1.5, Color32::from_white_alpha(200)),
            );
            painter.text(
                Pos2::new(doc.left() + 6.0, doc.top() + 4.0),
                egui::Align2::LEFT_TOP,
                "Before",
                egui::FontId::proportional(11.0),
                Color32::from_white_alpha(180),
            );
            painter.text(
                Pos2::new(doc.right() - 6.0, doc.top() + 4.0),
                egui::Align2::RIGHT_TOP,
                "After",
                egui::FontId::proportional(11.0),
                Color32::from_white_alpha(180),
            );
        }
    }

    painter.rect_stroke(
        doc,
        0.0,
        Stroke::new(1.0, Color32::from_white_alpha(50)),
        StrokeKind::Outside,
    );

    // Crop overlay.
    if state.cropping {
        draw_crop_overlay(&painter, state, &response, rect, doc, crop, &mut out);
    } else if let Some(ptr) = response.hover_pos() {
        out.clicked = Some(state.screen_to_norm(ptr, doc));
    }
    out.hovered = response.hovered();

    if loading {
        painter.text(
            doc.center(),
            egui::Align2::CENTER_CENTER,
            "rendering proof…",
            egui::FontId::proportional(13.0),
            Color32::from_white_alpha(190),
        );
    }
    (response, out)
}

fn draw_crop_overlay(
    painter: &egui::Painter,
    state: &mut CanvasState,
    response: &egui::Response,
    viewport: Rect,
    doc: Rect,
    crop: Crop,
    out: &mut CanvasOutput,
) {
    let c = crop.clamped();
    let crop_rect = Rect::from_min_max(
        state.norm_to_screen(c.x, c.y, doc),
        state.norm_to_screen(c.x + c.w, c.y + c.h, doc),
    );
    // Dim everything outside the crop.
    let dim = Color32::from_black_alpha(140);
    painter.rect_filled(
        Rect::from_min_max(doc.min, Pos2::new(doc.right(), crop_rect.top())),
        0.0,
        dim,
    );
    painter.rect_filled(
        Rect::from_min_max(Pos2::new(doc.left(), crop_rect.bottom()), doc.max),
        0.0,
        dim,
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(doc.left(), crop_rect.top()),
            Pos2::new(crop_rect.left(), crop_rect.bottom()),
        ),
        0.0,
        dim,
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(crop_rect.right(), crop_rect.top()),
            Pos2::new(doc.right(), crop_rect.bottom()),
        ),
        0.0,
        dim,
    );

    // Rule-of-thirds guides.
    for i in 1..3 {
        let t = i as f32 / 3.0;
        let x = crop_rect.left() + crop_rect.width() * t;
        let y = crop_rect.top() + crop_rect.height() * t;
        painter.line_segment(
            [
                Pos2::new(x, crop_rect.top()),
                Pos2::new(x, crop_rect.bottom()),
            ],
            Stroke::new(1.0, Color32::from_white_alpha(40)),
        );
        painter.line_segment(
            [
                Pos2::new(crop_rect.left(), y),
                Pos2::new(crop_rect.right(), y),
            ],
            Stroke::new(1.0, Color32::from_white_alpha(40)),
        );
    }
    painter.rect_stroke(
        crop_rect,
        0.0,
        Stroke::new(1.5, Color32::WHITE),
        StrokeKind::Inside,
    );

    // Handles.
    let handles = [
        (crop_rect.left_top(), CropHandle::TopLeft),
        (crop_rect.center_top(), CropHandle::Top),
        (crop_rect.right_top(), CropHandle::TopRight),
        (crop_rect.left_center(), CropHandle::Left),
        (crop_rect.right_center(), CropHandle::Right),
        (crop_rect.left_bottom(), CropHandle::BottomLeft),
        (crop_rect.center_bottom(), CropHandle::Bottom),
        (crop_rect.right_bottom(), CropHandle::BottomRight),
    ];
    for (p, _) in handles {
        let r = Rect::from_center_size(p, Vec2::splat(9.0));
        painter.rect_filled(r, 1.0, Color32::WHITE);
        painter.rect_stroke(r, 1.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Inside);
    }

    if state.drag.is_none() {
        if let Some(ptr) = response.interact_pointer_pos() {
            let norm = state.screen_to_norm(ptr, doc);
            // Hit tolerances are in screen pixels, converted to normalised units.
            let tol_x = (8.0 / doc.width().max(1.0)).clamp(0.004, 0.2);
            let tol_y = (8.0 / doc.height().max(1.0)).clamp(0.004, 0.2);
            let tol = tol_x.max(tol_y);
            let handle = c.handle_at(norm.x, norm.y, tol);
            if response.drag_started() && handle != CropHandle::None {
                state.drag = Some(handle);
                state.drag_start = c;
                state.drag_origin = norm;
                out.drag_started = true;
            }
        }
    }

    if let Some(handle) = state.drag {
        if response.dragged() {
            if let Some(ptr) = response.interact_pointer_pos() {
                let norm = state.screen_to_norm(ptr, doc);
                let dx = norm.x - state.drag_origin.x;
                let dy = norm.y - state.drag_origin.y;
                let updated = drag_crop(state.drag_start, handle, dx, dy);
                out.crop_changed = Some(updated);
            }
        }
        if response.drag_stopped() {
            state.drag = None;
            out.drag_finished = true;
        }
    }
    let _ = viewport;
}

/// Apply an aspect-ratio preset to a crop.
pub fn aspect_preset(index: usize, img_w: u32, img_h: u32) -> Option<Crop> {
    let (_, ratio) = CROP_ASPECTS.get(index).copied()?;
    match ratio {
        None => None,
        Some(r) if r <= 0.0 => Some(Crop::default()),
        Some(r) => Some(crate::develop::crop_for_aspect(img_w, img_h, r)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_and_transforms_roundtrip() {
        let mut c = CanvasState::new();
        let viewport = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(800.0, 600.0));
        c.fit(viewport, 4000, 3000);
        assert!(c.zoom < 1.0);
        let doc = c.doc_rect(viewport, 4000, 3000);
        let p = c.norm_to_screen(0.25, 0.75, doc);
        let back = c.screen_to_norm(p, doc);
        assert!((back.x - 0.25).abs() < 1e-4 && (back.y - 0.75).abs() < 1e-4);
        assert!(doc.width() <= viewport.width() + 1.0);
    }

    #[test]
    fn screen_to_norm_clamps_outside_points() {
        let c = CanvasState::new();
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
        let doc = c.doc_rect(viewport, 100, 100);
        let p = c.screen_to_norm(Pos2::new(-500.0, 900.0), doc);
        assert_eq!(p.x, 0.0);
        assert_eq!(p.y, 1.0);
    }

    #[test]
    fn aspect_presets_map_to_ratios() {
        assert!(
            aspect_preset(0, 3000, 2000).is_none(),
            "Free aspect means no change"
        );
        let original = aspect_preset(1, 3000, 2000).unwrap();
        assert!(original.is_full());
        let square = aspect_preset(2, 3000, 2000).unwrap();
        let (w, h) = square.output_size(3000, 2000);
        assert_eq!(w, h, "1:1 preset must be square");
        assert!(aspect_preset(99, 100, 100).is_none());
    }
}
