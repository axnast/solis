//! The central canvas: proof rendering, rulers, overlays and pointer tool handling.

use crate::tools::{self, Gesture, SelectMode, Tool};
use crate::ui::CanvasApp;
use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use solis_geom::{Point, Rect as GRect};
use solis_image::selection::Selection;

impl CanvasApp {
    /// Draw the document canvas and run the active tool.
    pub(crate) fn canvas_area(&mut self, ui: &mut egui::Ui) {
        self.rebuild_proof();
        let doc_w = self.host.doc.width;
        let doc_h = self.host.doc.height;
        let proof = match self.proof() {
            Some(p) => p.clone(),
            None => solis_image::Surface::new(doc_w.max(1), doc_h.max(1)),
        };

        // Fit the view on the first frame after a document change.
        let avail = ui.available_rect_before_wrap();
        if self.state.fit_pending {
            self.canvas.fit(avail, doc_w, doc_h);
            self.state.fit_pending = false;
        }

        if self.prefs.rulers {
            self.draw_rulers(ui, avail, doc_w, doc_h);
        }

        let (response, doc_ptr) = self.canvas.show_with_response(
            ui,
            &proof,
            self.state.revision,
            Color32::from_rgb(28, 29, 33),
        );
        let viewport = self.canvas.viewport_rect();
        self.state.cursor_doc = doc_ptr.map(|p| Point::new(p.x, p.y));
        self.state.cursor_left = doc_ptr.is_none();
        self.cursor_px = doc_ptr.and_then(|p| {
            if p.x >= 0.0 && p.y >= 0.0 && p.x < doc_w as f32 && p.y < doc_h as f32 {
                Some((p.x as u32, p.y as u32))
            } else {
                None
            }
        });

        // Overlays: selection, brush cursor, gesture preview.
        let painter = ui.painter_at(viewport);
        self.draw_selection(&painter, doc_w, doc_h);
        self.draw_gesture(&painter, doc_w, doc_h);
        if self.prefs.brush_cursor && self.state.tool.paints() && !self.state.cursor_left {
            if let Some(p) = doc_ptr {
                let radius = (self.state.brush.brush.size * 0.5).max(1.0);
                let zoom = self.canvas.zoom;
                let center = self.canvas.doc_to_screen(p, viewport, doc_w, doc_h);
                painter.circle_stroke(center, radius * zoom, Stroke::new(1.0, Color32::WHITE));
                painter.circle_stroke(
                    center,
                    radius * zoom + 1.0,
                    Stroke::new(1.0, Color32::from_black_alpha(140)),
                );
            }
        }
        let rect = response.rect;
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, Color32::from_white_alpha(18)),
            egui::StrokeKind::Inside,
        );

        // Tool interaction.
        self.handle_tool_input(ui, &response, doc_ptr, doc_w, doc_h);
    }

    // ------------------------------------------------------------- overlays

    fn draw_selection(&self, painter: &egui::Painter, doc_w: u32, doc_h: u32) {
        let Some(mask) = &self.host.doc.selection else {
            return;
        };
        if mask.1 != doc_w || mask.2 != doc_h {
            return;
        }
        let view = self.canvas.viewport_rect();
        let zoom = self.canvas.zoom;
        // Outline: draw the boundary of the mask as dashes on a coarse grid so it costs
        // little even for large documents.
        let step = ((doc_w as f32 / 400.0).ceil() as u32).max(1);
        let w = doc_w as usize;
        let mut path = Vec::new();
        for y in (0..doc_h).step_by(step as usize) {
            for x in (0..doc_w).step_by(step as usize) {
                let inside = mask.0[y as usize * w + x as usize] > 127;
                if !inside {
                    continue;
                }
                let left = x >= step && mask.0[y as usize * w + (x - step) as usize] > 127;
                let right = x + step < doc_w && mask.0[y as usize * w + (x + step) as usize] > 127;
                let up = y >= step && mask.0[(y - step) as usize * w + x as usize] > 127;
                let down = y + step < doc_h && mask.0[(y + step) as usize * w + x as usize] > 127;
                if left && right && up && down {
                    continue;
                }
                let p =
                    self.canvas
                        .doc_to_screen(Pos2::new(x as f32, y as f32), view, doc_w, doc_h);
                if p.x < view.left() - 4.0
                    || p.x > view.right() + 4.0
                    || p.y < view.top() - 4.0
                    || p.y > view.bottom() + 4.0
                {
                    continue;
                }
                path.push(p);
            }
        }
        for p in path {
            painter.rect_filled(
                Rect::from_center_size(p, Vec2::splat(zoom.max(1.0))),
                0.0,
                Color32::WHITE,
            );
        }
        let _ = &mut Vec::<u8>::new();
    }

    fn draw_gesture(&self, painter: &egui::Painter, doc_w: u32, doc_h: u32) {
        let view = self.canvas.viewport_rect();
        let to = |p: Point| {
            self.canvas
                .doc_to_screen(Pos2::new(p.x, p.y), view, doc_w, doc_h)
        };
        let white = Stroke::new(1.5, Color32::WHITE);
        let dashed = Stroke::new(1.0, Color32::from_white_alpha(160));
        match &self.state.gesture {
            Gesture::Rect { start, current } | Gesture::Crop { start, current } => {
                let a = to(*start);
                let b = to(*current);
                let r = Rect::from_two_pos(a, b);
                painter.rect_stroke(r, 0.0, white, egui::StrokeKind::Inside);
                painter.rect_stroke(r.expand(1.0), 0.0, dashed, egui::StrokeKind::Outside);
            }
            Gesture::Ellipse { start, current } => {
                let a = to(*start);
                let b = to(*current);
                let r = Rect::from_two_pos(a, b);
                let mut pts = Vec::with_capacity(65);
                for i in 0..=64 {
                    let t = i as f32 / 64.0 * std::f32::consts::TAU;
                    pts.push(
                        r.center()
                            + Vec2::new(r.width() * 0.5 * t.cos(), r.height() * 0.5 * t.sin()),
                    );
                }
                painter.add(egui::Shape::line(pts, white));
            }
            Gesture::Lasso { points } | Gesture::Poly { points, .. } => {
                if points.len() >= 2 {
                    let pts: Vec<Pos2> = points.iter().map(|p| to(*p)).collect();
                    painter.add(egui::Shape::line(pts, white));
                }
                if let Gesture::Poly { current, .. } = &self.state.gesture {
                    if let Some(last) = points.last() {
                        painter.line_segment([to(*last), to(*current)], dashed);
                    }
                }
            }
            Gesture::Gradient { start, current } => {
                let a = to(*start);
                let b = to(*current);
                painter.line_segment([a, b], Stroke::new(2.0, Color32::from_rgb(120, 200, 255)));
                painter.circle_filled(a, 5.0, Color32::WHITE);
                painter.circle_filled(b, 5.0, Color32::from_rgb(120, 200, 255));
            }
            Gesture::Shape { start, current } => {
                let a = to(*start);
                let b = to(*current);
                painter.rect_stroke(
                    Rect::from_two_pos(a, b),
                    0.0,
                    dashed,
                    egui::StrokeKind::Inside,
                );
            }
            _ => {}
        }
        // Polygon lasso points picked so far.
        if self.state.tool == Tool::PolySelect && !self.state.poly_points.is_empty() {
            let pts: Vec<Pos2> = self.state.poly_points.iter().map(|p| to(*p)).collect();
            if pts.len() >= 2 {
                painter.add(egui::Shape::line(pts.clone(), white));
            }
            for p in &pts {
                painter.circle_filled(*p, 3.5, Color32::WHITE);
            }
            if let (Some(last), Some(cursor)) = (pts.last(), self.state.cursor_doc) {
                painter.line_segment([*last, to(cursor)], dashed);
            }
        }
    }

    fn draw_rulers(&self, ui: &mut egui::Ui, avail: Rect, doc_w: u32, doc_h: u32) {
        let bar = 18.0;
        let zoom = self.canvas.zoom;
        let view = Rect::from_min_size(
            Pos2::new(avail.left() + bar * 0.0, avail.top() + bar),
            Vec2::new(avail.width(), avail.height() - bar),
        );
        let painter = ui.painter_at(avail);
        let bg = Color32::from_rgb(20, 21, 24);
        painter.rect_filled(
            Rect::from_min_size(avail.min, Vec2::new(avail.width(), bar)),
            0.0,
            bg,
        );
        // Step chosen so labels are at least 60px apart.
        let mut step = 10.0f32;
        while step * zoom < 60.0 {
            step *= if (step / zoom).log10().fract() < 0.5 {
                2.0
            } else {
                2.5
            };
            if step > 10_000.0 {
                break;
            }
        }
        let origin_x = view.center().x + self.canvas.pan.x - doc_w as f32 * zoom * 0.5;
        let mut x = -(origin_x - view.left()) / zoom;
        x = (x / step).floor() * step;
        while x * zoom + origin_x < view.right() {
            let px = origin_x + x * zoom;
            if px >= view.left() {
                painter.line_segment(
                    [
                        Pos2::new(px, avail.top() + bar * 0.6),
                        Pos2::new(px, avail.top() + bar),
                    ],
                    Stroke::new(1.0, Color32::from_white_alpha(90)),
                );
                painter.text(
                    Pos2::new(px + 3.0, avail.top() + 2.0),
                    egui::Align2::LEFT_TOP,
                    format!("{}", x as i32),
                    egui::FontId::monospace(10.0),
                    Color32::from_white_alpha(150),
                );
            }
            x += step;
        }
        let _ = doc_h;
    }

    // -------------------------------------------------------- tool handling

    fn handle_tool_input(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        doc_ptr: Option<Pos2>,
        doc_w: u32,
        doc_h: u32,
    ) {
        let p = match doc_ptr {
            Some(p) => Point::new(p.x, p.y),
            None => return,
        };
        let in_bounds = p.x >= 0.0 && p.y >= 0.0 && p.x < doc_w as f32 && p.y < doc_h as f32;
        let alt = ui.input(|i| i.modifiers.alt);
        let tool = self.state.tool;

        // Alt+click with the clone tool sets the sample source.
        if tool == Tool::Clone && alt && response.clicked() {
            self.state.clone_offset = Some(p);
            self.state
                .notify(format!("Clone source set at {:.0},{:.0}", p.x, p.y), true);
            return;
        }
        // Eyedropper style sampling with Alt on painting tools.
        if alt && matches!(tool, Tool::Brush | Tool::Fill) && response.clicked() {
            if let Some(surface) = self.proof() {
                let sx = (p.x * (surface.width as f32 / doc_w as f32)) as u32;
                let sy = (p.y * (surface.height as f32 / doc_h as f32)) as u32;
                let c = surface.get(sx.min(surface.width - 1), sy.min(surface.height - 1));
                self.state.brush.color = c;
                self.picker.color = c;
                self.state
                    .notify(format!("Picked #{:02X}{:02X}{:02X}", c.r, c.g, c.b), true);
            }
            return;
        }

        // Selection tools.
        if tool.is_selection() {
            if response.drag_started() || (response.clicked() && tool == Tool::MagicWand) {
                match tool {
                    Tool::RectSelect => {
                        self.state.gesture = Gesture::Rect {
                            start: p,
                            current: p,
                        }
                    }
                    Tool::EllipseSelect => {
                        self.state.gesture = Gesture::Ellipse {
                            start: p,
                            current: p,
                        }
                    }
                    Tool::Lasso => self.state.gesture = Gesture::Lasso { points: vec![p] },
                    Tool::MagicWand => {
                        if let Some(surf) = self.proof() {
                            let sel = tools::magic_wand(surf, p, self.prefs.wand_tolerance);
                            let mut sel = rescale_selection(&sel, doc_w, doc_h);
                            if let Some(existing) = self.active_selection() {
                                match self.state.select_mode {
                                    SelectMode::Replace => {}
                                    SelectMode::Add => sel.union(&existing),
                                    SelectMode::Subtract => {
                                        let mut e = existing;
                                        e.subtract(&sel);
                                        sel = e;
                                    }
                                    SelectMode::Intersect => {
                                        let mut e = existing;
                                        e.intersect(&sel);
                                        sel = e;
                                    }
                                }
                            }
                            if self.prefs.feather > 0 {
                                sel.feather(self.prefs.feather);
                            }
                            self.host.doc.set_selection(Some(sel));
                            self.touch();
                        }
                    }
                    _ => {}
                }
            }
            if response.dragged() {
                match &mut self.state.gesture {
                    Gesture::Rect { current, .. } | Gesture::Ellipse { current, .. } => {
                        *current = p
                    }
                    Gesture::Lasso { points }
                        if points.last().map(|l| l.dist(p) > 1.5).unwrap_or(true) =>
                    {
                        points.push(p);
                    }
                    _ => {}
                }
            }
            if response.drag_stopped() {
                self.commit_gesture();
            }
            if tool == Tool::PolySelect && response.clicked() && !response.dragged() {
                self.state.poly_points.push(p);
                if response.double_clicked() {
                    self.close_polygon();
                }
            }
            return;
        }

        match tool {
            Tool::Crop => {
                if response.drag_started() {
                    self.state.gesture = Gesture::Crop {
                        start: p,
                        current: p,
                    };
                }
                if response.dragged() {
                    if let Gesture::Crop { current, .. } = &mut self.state.gesture {
                        *current = p;
                    }
                }
                if response.drag_stopped() {
                    self.commit_gesture();
                }
            }
            Tool::Gradient => {
                if response.drag_started() && in_bounds {
                    self.state.gesture = Gesture::Gradient {
                        start: p,
                        current: p,
                    };
                }
                if response.dragged() {
                    if let Gesture::Gradient { current, .. } = &mut self.state.gesture {
                        *current = p;
                    }
                }
                if response.drag_stopped() {
                    self.commit_gesture();
                }
            }
            Tool::Picker => {
                if (response.clicked() || response.dragged()) && in_bounds {
                    if let Some(surface) = self.proof() {
                        let sx = (p.x * (surface.width as f32 / doc_w as f32)) as u32;
                        let sy = (p.y * (surface.height as f32 / doc_h as f32)) as u32;
                        let c = surface.get(sx.min(surface.width - 1), sy.min(surface.height - 1));
                        self.state.brush.color = c;
                        self.picker.color = c;
                    }
                }
            }
            Tool::Fill => {
                if response.clicked() && in_bounds {
                    let color = self.state.brush.color;
                    self.checkpoint("Bucket Fill");
                    if ops_fill(&mut self.host.doc, p, color, self.prefs.wand_tolerance) {
                        self.after_edit("Bucket fill");
                    } else {
                        self.host.undo();
                    }
                }
            }
            Tool::Text => {
                if response.clicked() && in_bounds {
                    self.state.gesture = Gesture::Text { start: p };
                    self.commit_gesture();
                }
            }
            Tool::ShapeRect | Tool::ShapeEllipse | Tool::ShapeLine => {
                if response.drag_started() && in_bounds {
                    self.state.gesture = Gesture::Shape {
                        start: p,
                        current: p,
                    };
                }
                if response.dragged() {
                    if let Gesture::Shape { current, .. } = &mut self.state.gesture {
                        *current = p;
                    }
                }
                if response.drag_stopped() {
                    self.commit_gesture();
                }
            }
            Tool::Move => {
                if response.drag_started() && in_bounds {
                    let off = self.host.doc.active().map(|l| l.offset).unwrap_or([0, 0]);
                    self.state.gesture = Gesture::Transform {
                        start: p,
                        current: p,
                        layer_offset: off,
                    };
                }
                if response.dragged() {
                    if let Gesture::Transform {
                        start,
                        layer_offset,
                        ..
                    } = self.state.gesture
                    {
                        let dx = (p.x - start.x).round() as i32;
                        let dy = (p.y - start.y).round() as i32;
                        let idx = self.host.doc.active_layer;
                        if let Some(l) = self.host.doc.layers.get_mut(idx) {
                            l.offset = [layer_offset[0] + dx, layer_offset[1] + dy];
                        }
                        self.state.gesture = Gesture::Transform {
                            start,
                            current: p,
                            layer_offset,
                        };
                    }
                }
                if response.drag_stopped() {
                    if let Gesture::Transform { .. } = self.state.gesture {
                        self.touch();
                        self.state.notify("Layer moved", true);
                    }
                    self.state.gesture = Gesture::None;
                }
            }
            Tool::Brush | Tool::Eraser | Tool::Clone | Tool::Healing => {
                if response.drag_started() && in_bounds {
                    self.checkpoint(match tool {
                        Tool::Eraser => "Erase",
                        Tool::Clone => "Clone Stamp",
                        Tool::Healing => "Healing Brush",
                        _ => "Brush",
                    });
                    self.state.stroke_seed = self
                        .state
                        .stroke_seed
                        .wrapping_mul(1664525)
                        .wrapping_add(1013904223);
                    self.state.gesture = Gesture::Stroke { last: p };
                    self.paint_segment(p, p);
                }
                if response.dragged() {
                    if let Gesture::Stroke { last } = self.state.gesture {
                        self.paint_segment(last, p);
                        self.state.gesture = Gesture::Stroke { last: p };
                    }
                }
                if response.drag_stopped() {
                    if matches!(self.state.gesture, Gesture::Stroke { .. }) {
                        self.touch();
                    }
                    self.state.gesture = Gesture::None;
                }
                if response.clicked() && !response.dragged() && in_bounds {
                    self.checkpoint("Dab");
                    self.state.gesture = Gesture::Stroke { last: p };
                    self.paint_segment(p, p);
                    self.state.gesture = Gesture::None;
                    self.touch();
                }
            }
            _ => {}
        }
    }

    /// Paint a stroke segment with the active tool.
    fn paint_segment(&mut self, a: Point, b: Point) {
        let seed = self.state.stroke_seed;
        let color = self.state.brush.color;
        let pressure = self.state.pressure;
        let radius = (self.state.brush.brush.size * 0.5).max(1.0);
        let tool = self.state.tool;
        let ok;
        match tool {
            Tool::Eraser => {
                let mut brush = self.state.brush.brush.clone();
                brush.mode = solis_image::brush::BrushMode::Erase;
                ok = crate::ops::brush_segment(
                    &mut self.host.doc,
                    &brush,
                    a,
                    b,
                    color,
                    pressure,
                    seed,
                );
            }
            Tool::Clone => {
                let offset = self.state.clone_offset.unwrap_or(Point::new(0.0, 0.0));
                let source = Point::new(a.x + offset.x, a.y + offset.y);
                let dest_off = Point::new(source.x - a.x, source.y - a.y);
                ok = crate::ops::clone_stamp(
                    &mut self.host.doc,
                    dest_off,
                    a,
                    radius,
                    self.state.brush.brush.opacity,
                );
                if a.dist(b) > 0.5 {
                    let source_b = Point::new(b.x + offset.x, b.y + offset.y);
                    let off_b = Point::new(source_b.x - b.x, source_b.y - b.y);
                    crate::ops::clone_stamp(
                        &mut self.host.doc,
                        off_b,
                        b,
                        radius,
                        self.state.brush.brush.opacity,
                    );
                }
            }
            Tool::Healing => {
                ok = crate::ops::heal_spot(&mut self.host.doc, a, radius.max(3.0));
            }
            _ => {
                let brush = self.state.brush.brush.clone();
                ok = crate::ops::brush_segment(
                    &mut self.host.doc,
                    &brush,
                    a,
                    b,
                    color,
                    pressure,
                    seed,
                );
            }
        }
        if ok {
            self.touch();
        }
    }
}

/// Convert a selection built at proof resolution to document resolution.
fn rescale_selection(sel: &Selection, doc_w: u32, doc_h: u32) -> Selection {
    if sel.width == doc_w && sel.height == doc_h {
        return sel.clone();
    }
    let mut out = Selection::empty(doc_w, doc_h);
    let sx = sel.width as f32 / doc_w as f32;
    let sy = sel.height as f32 / doc_h as f32;
    for y in 0..doc_h {
        for x in 0..doc_w {
            let ox = ((x as f32 * sx) as u32).min(sel.width.saturating_sub(1));
            let oy = ((y as f32 * sy) as u32).min(sel.height.saturating_sub(1));
            out.mask[(y * doc_w + x) as usize] = sel.at(ox, oy);
        }
    }
    out
}

/// Flood fill from `seed` on the active raster layer, clipped to the selection.
fn ops_fill(
    doc: &mut crate::doc::Document,
    seed: Point,
    color: solis_color::Rgba8,
    tolerance: f32,
) -> bool {
    let selection = doc.selection.as_ref().map(|m| m.0.clone());
    let Some(surface) = crate::ops::active_raster_mut(doc) else {
        return false;
    };
    let w = surface.width;
    let h = surface.height;
    let sx = seed.x.floor() as i64;
    let sy = seed.y.floor() as i64;
    if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
        return false;
    }
    let target = surface.get(sx as u32, sy as u32).to_f32();
    let tol = tolerance.clamp(0.0, 1.0) * 1.732;
    let similar = |c: solis_color::Rgba8| -> bool {
        let v = c.to_f32();
        let d =
            ((v[0] - target[0]).powi(2) + (v[1] - target[1]).powi(2) + (v[2] - target[2]).powi(2))
                .sqrt();
        d <= tol
    };
    let mut seen = vec![false; (w * h) as usize];
    let mut stack = vec![(sx as u32, sy as u32)];
    let mut any = false;
    while let Some((x, y)) = stack.pop() {
        let i = (y * w + x) as usize;
        if seen[i] {
            continue;
        }
        if !similar(surface.get(x, y)) {
            continue;
        }
        seen[i] = true;
        if let Some(m) = &selection {
            if m[i] == 0 {
                continue;
            }
        }
        any = true;
        surface.set(x, y, color);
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
    any
}

/// Bounds of a non-empty mask, used by the layer thumbnails.
pub fn mask_bounds(sel: &Selection) -> Option<GRect> {
    sel.bounds()
}
