//! The central canvas: proof rendering, rulers, overlays and pointer tool handling.
//!
//! All geometry is handled in document coordinates; only the overlay and the cursor
//! readout convert to screen space.

use crate::doc::{self, LiveShape, PaintStyle, VectorObject};
use crate::state::{self, Gesture, Tool};
use crate::ui::VectorApp;
use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use solis_color::Rgba8;
use solis_geom::{Affine, Path, Point, Rect as GRect};

impl VectorApp {
    /// Draw the document canvas and run the active tool.
    pub(crate) fn canvas_area(&mut self, ui: &mut egui::Ui) {
        self.rebuild_proof();
        let ab = self.host.doc.artboard().clone();
        let doc_w = ab.width.max(1.0) as u32;
        let doc_h = ab.height.max(1.0) as u32;
        let proof = match self.proof() {
            Some(p) => p.clone(),
            None => solis_image::Surface::new(doc_w, doc_h),
        };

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
        // The canvas reports pointer position in proof pixels; add the artboard offset
        // so everything downstream works in document units.
        self.state.cursor_doc = doc_ptr.map(|p| {
            let s = self.device_scale();
            Point::new(p.x / s + ab.offset_x, p.y / s + ab.offset_y)
        });

        let painter = ui.painter_at(viewport);
        self.draw_guides(&painter, &ab, doc_w, doc_h);
        self.draw_selection(&painter, doc_w, doc_h);
        self.draw_gesture(&painter, doc_w, doc_h);
        self.draw_pen_preview(&painter, doc_w, doc_h);
        if self.state.tool.paints() || self.state.tool == Tool::Pen {
            if let Some(p) = self.state.cursor_doc {
                let r = (self.state.stroke.width * 0.5).max(1.0);
                self.canvas.overlay(&painter, doc_w, doc_h).brush_circle(
                    p.x - ab.offset_x,
                    p.y - ab.offset_y,
                    r,
                    Color32::WHITE,
                );
            }
        }
        painter.rect_stroke(
            response.rect,
            0.0,
            Stroke::new(1.0, Color32::from_white_alpha(18)),
            egui::StrokeKind::Inside,
        );

        self.handle_tool_input(ui, &response, doc_ptr, doc_w, doc_h);
    }

    /// Convert a document-space point to a canvas (proof-pixel) coordinate.
    fn to_canvas(&self, p: Point) -> Point {
        let ab = self.host.doc.artboard();
        Point::new(
            (p.x - ab.offset_x) * self.device_scale(),
            (p.y - ab.offset_y) * self.device_scale(),
        )
    }

    /// Convert a canvas (proof-pixel) point back into document space.
    fn from_canvas(&self, p: Point) -> Point {
        let ab = self.host.doc.artboard();
        let s = self.device_scale();
        Point::new(p.x / s + ab.offset_x, p.y / s + ab.offset_y)
    }

    // ------------------------------------------------------------- rulers

    fn draw_rulers(&self, ui: &mut egui::Ui, avail: Rect, doc_w: u32, doc_h: u32) {
        let band = 18.0;
        let painter = ui.painter_at(avail);
        let bg = Color32::from_rgb(24, 25, 29);
        let top = Rect::from_min_size(avail.min, Vec2::new(avail.width(), band));
        let left = Rect::from_min_size(avail.min, Vec2::new(band, avail.height()));
        painter.rect_filled(top, 0.0, bg);
        painter.rect_filled(left, 0.0, bg);
        painter.line_segment(
            [
                Pos2::new(avail.left(), avail.top() + band),
                Pos2::new(avail.right(), avail.top() + band),
            ],
            Stroke::new(1.0, Color32::from_white_alpha(30)),
        );
        painter.line_segment(
            [
                Pos2::new(avail.left() + band, avail.top()),
                Pos2::new(avail.left() + band, avail.bottom()),
            ],
            Stroke::new(1.0, Color32::from_white_alpha(30)),
        );

        // Choose a tick step that yields 40-120 px between labelled ticks.
        let zoom = self.canvas.zoom * self.device_scale();
        let mut step = 1.0f32;
        for candidate in [
            1.0f32, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0,
        ] {
            if candidate * zoom >= 48.0 {
                step = candidate;
                break;
            }
            step = candidate;
        }
        let view = self.canvas.viewport_rect();
        let origin = self
            .canvas
            .doc_to_screen(Pos2::new(0.0, 0.0), view, doc_w, doc_h);
        let text_color = Color32::from_rgb(160, 165, 175);
        // Horizontal ruler.
        let mut i = 0;
        while i < 400 {
            let value = i as f32 * step;
            let x = origin.x + value * zoom;
            if x > avail.right() {
                break;
            }
            if x >= avail.left() + band {
                painter.line_segment(
                    [
                        Pos2::new(x, avail.top() + band - 6.0),
                        Pos2::new(x, avail.top() + band),
                    ],
                    Stroke::new(1.0, Color32::from_white_alpha(60)),
                );
                if i % 2 == 0 {
                    painter.text(
                        Pos2::new(x + 2.0, avail.top() + 1.0),
                        egui::Align2::LEFT_TOP,
                        format!("{value:.0}"),
                        egui::FontId::monospace(9.0),
                        text_color,
                    );
                }
            }
            i += 1;
        }
        // Vertical ruler.
        let mut i = 0;
        while i < 400 {
            let value = i as f32 * step;
            let y = origin.y + value * zoom;
            if y > avail.bottom() {
                break;
            }
            if y >= avail.top() + band {
                painter.line_segment(
                    [
                        Pos2::new(avail.left() + band - 6.0, y),
                        Pos2::new(avail.left() + band, y),
                    ],
                    Stroke::new(1.0, Color32::from_white_alpha(60)),
                );
                if i % 2 == 0 {
                    painter.text(
                        Pos2::new(avail.left() + 1.0, y + 2.0),
                        egui::Align2::LEFT_TOP,
                        format!("{value:.0}"),
                        egui::FontId::monospace(9.0),
                        text_color,
                    );
                }
            }
            i += 1;
        }
    }

    // ------------------------------------------------------------- overlays

    fn draw_guides(&self, painter: &egui::Painter, _ab: &doc::Artboard, doc_w: u32, doc_h: u32) {
        if !self.prefs.show_guides {
            return;
        }
        let ov = self.canvas.overlay(painter, doc_w, doc_h);
        let c = Color32::from_rgb(90, 190, 255);
        for x in &self.host.doc.guides_x {
            ov.line(
                *x,
                -1e5,
                *x,
                1e5,
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 90),
            );
        }
        for y in &self.host.doc.guides_y {
            ov.line(
                -1e5,
                *y,
                1e5,
                *y,
                Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 90),
            );
        }
    }

    fn draw_selection(&self, painter: &egui::Painter, doc_w: u32, doc_h: u32) {
        let doc = &self.host.doc;
        let ov = self.canvas.overlay(painter, doc_w, doc_h);
        let ids = doc.selected_ids();
        if ids.is_empty() {
            return;
        }
        let accent = Color32::from_rgb(120, 170, 250);
        for o in doc.objects.iter().filter(|o| ids.contains(&o.id)) {
            if !o.visible {
                continue;
            }
            // Object outline: flattened path drawn as a thin accent line.
            let path = o.world_path();
            for poly in path.flatten(0.4) {
                let pts: Vec<Pos2> = poly.iter().map(|p| ov.to_screen(p.x, p.y)).collect();
                if pts.len() >= 2 {
                    painter.add(egui::Shape::line(pts, Stroke::new(1.0, accent)));
                }
            }
            if self.state.show_anchors && o.live.is_none() {
                for sp in &path.subpaths {
                    for p in sp.all_points() {
                        ov.handle(p.x, p.y, Color32::WHITE);
                    }
                }
            }
        }
        if !self.state.show_bbox {
            return;
        }
        if let Some(b) = crate::ops::selection_bounds(doc) {
            ov.dashed_rect(b.x, b.y, b.w, b.h);
            // Eight scale handles plus a rotate handle above the box.
            for (hx, hy) in [
                (b.x, b.y),
                (b.center().x, b.y),
                (b.max_x(), b.y),
                (b.max_x(), b.center().y),
                (b.max_x(), b.max_y()),
                (b.center().x, b.max_y()),
                (b.x, b.max_y()),
                (b.x, b.center().y),
            ] {
                ov.handle(hx, hy, accent);
            }
            ov.handle(
                b.center().x,
                b.y - 28.0 / self.canvas.zoom.max(0.05),
                Color32::from_rgb(250, 200, 90),
            );
        }
    }

    fn draw_gesture(&self, painter: &egui::Painter, doc_w: u32, doc_h: u32) {
        let ov = self.canvas.overlay(painter, doc_w, doc_h);
        let white = Stroke::new(1.5, Color32::WHITE);
        match &self.state.gesture {
            Gesture::Shape { start, current } => {
                let Some(live) = state::shape_from_drag(
                    self.state.tool,
                    *start,
                    *current,
                    &self.prefs,
                    self.modifiers_shift,
                ) else {
                    return;
                };
                let path = live.to_path();
                let ab = self.host.doc.artboard();
                for poly in path.flatten(0.5) {
                    let pts: Vec<Pos2> = poly
                        .iter()
                        .map(|p| ov.to_screen(p.x - ab.offset_x, p.y - ab.offset_y))
                        .collect();
                    if pts.len() >= 2 {
                        painter.add(egui::Shape::line(pts, white));
                    }
                }
            }
            Gesture::Marquee { start, current } => {
                let r = GRect::from_points(*start, *current);
                let ab = self.host.doc.artboard();
                ov.dashed_rect(r.x - ab.offset_x, r.y - ab.offset_y, r.w, r.h);
            }
            Gesture::Freehand { points } => {
                let ab = self.host.doc.artboard();
                let pts: Vec<Pos2> = points
                    .iter()
                    .map(|p| ov.to_screen(p.x - ab.offset_x, p.y - ab.offset_y))
                    .collect();
                if pts.len() >= 2 {
                    painter.add(egui::Shape::line(
                        pts,
                        Stroke::new(2.0, Color32::from_rgb(120, 200, 255)),
                    ));
                }
            }
            Gesture::Lasso { points } => {
                let ab = self.host.doc.artboard();
                let pts: Vec<Pos2> = points
                    .iter()
                    .map(|p| ov.to_screen(p.x - ab.offset_x, p.y - ab.offset_y))
                    .collect();
                if pts.len() >= 2 {
                    painter.add(egui::Shape::line(
                        pts,
                        Stroke::new(1.0, Color32::from_rgb(255, 220, 120)),
                    ));
                }
            }
            Gesture::Move { .. }
            | Gesture::Scale { .. }
            | Gesture::Rotate { .. }
            | Gesture::PenPath { .. }
            | Gesture::None => {}
        }
    }

    fn draw_pen_preview(&self, painter: &egui::Painter, doc_w: u32, doc_h: u32) {
        let pts = &self.state.pen_points;
        if pts.is_empty() {
            return;
        }
        let ov = self.canvas.overlay(painter, doc_w, doc_h);
        let ab = self.host.doc.artboard();
        let accent = Color32::from_rgb(120, 200, 255);
        let mut screen: Vec<Pos2> = pts
            .iter()
            .map(|p| ov.to_screen(p.x - ab.offset_x, p.y - ab.offset_y))
            .collect();
        if let Some(cur) = self.state.cursor_doc {
            screen.push(ov.to_screen(cur.x - ab.offset_x, cur.y - ab.offset_y));
        }
        if screen.len() >= 2 {
            painter.add(egui::Shape::line(screen.clone(), Stroke::new(1.5, accent)));
        }
        for p in pts {
            ov.handle(p.x - ab.offset_x, p.y - ab.offset_y, accent);
        }
    }

    // ------------------------------------------------------------- tool input

    fn handle_tool_input(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        doc_ptr: Option<Pos2>,
        doc_w: u32,
        doc_h: u32,
    ) {
        self.modifiers_shift = ui.input(|i| i.modifiers.shift);
        let alt = ui.input(|i| i.modifiers.alt);
        let ab = self.host.doc.artboard().clone();
        let to_doc = |p: Pos2| {
            Point::new(
                p.x / self.device_scale() + ab.offset_x,
                p.y / self.device_scale() + ab.offset_y,
            )
        };
        let cursor = doc_ptr.map(to_doc);

        // --- zoom tool: click to zoom in, Alt+click to zoom out
        if self.state.tool == Tool::Zoom {
            if response.clicked() {
                let factor = if alt { 1.0 / 1.25 } else { 1.25 };
                self.canvas.zoom = (self.canvas.zoom * factor).clamp(0.02, 64.0);
            }
            return;
        }
        // --- hand tool pans via drag (the canvas view also pans with Space/middle drag)
        if self.state.tool == Tool::Hand {
            if response.dragged() {
                self.canvas.pan += response.drag_delta();
            }
            return;
        }

        let Some(p) = cursor else {
            // Pointer left the canvas: finish any in-progress gesture cleanly.
            if response.drag_stopped() {
                self.finish_gesture(ui, doc_w, doc_h);
            }
            return;
        };
        let snapped = if self.prefs.snap_guides && !self.modifiers_shift {
            let (sp, hint) = state::snap_point(&self.host.doc, p, &self.prefs, self.canvas.zoom);
            self.state.snap_hint = hint;
            sp
        } else {
            p
        };

        // ---- drag-based shape tools
        if self.state.tool.is_drag_shape() {
            if response.drag_started() {
                self.checkpoint("Draw Shape");
                self.state.gesture = Gesture::Shape {
                    start: snapped,
                    current: snapped,
                };
            }
            if response.dragged() {
                if let Gesture::Shape { start, .. } = self.state.gesture {
                    self.state.gesture = Gesture::Shape {
                        start,
                        current: snapped,
                    };
                }
            }
            if response.drag_stopped() {
                if let Gesture::Shape { start, current } = self.state.gesture.clone() {
                    if let Some(live) = state::shape_from_drag(
                        self.state.tool,
                        start,
                        current,
                        &self.prefs,
                        self.modifiers_shift,
                    ) {
                        self.add_live_shape_pub(live);
                    } else {
                        self.host.undo();
                    }
                    self.state.gesture = Gesture::None;
                }
            }
            return;
        }

        // ---- type tool
        if self.state.tool == Tool::Text {
            if response.clicked() {
                self.checkpoint("Add Type");
                let id = self.host.doc.alloc_id();
                let obj = crate::text::make_text_object(
                    id,
                    self.fonts_ref(),
                    crate::text::DEFAULT_TEXT,
                    self.state.text_style.clone(),
                    self.state.text_max_width,
                    p,
                );
                let idx = self.host.doc.insert(obj, true);
                let oid = self.host.doc.objects[idx].id;
                self.host.doc.select_only(oid);
                self.text_buffer = crate::text::DEFAULT_TEXT.to_string();
                self.text_target = Some(oid);
                self.dialog = crate::ui::Dialog::TextEdit;
                self.after_edit("Type object created");
            }
            return;
        }

        // ---- eyedropper
        if self.state.tool == Tool::Eyedropper {
            if response.clicked() {
                if let Some(i) =
                    crate::ops::object_at(&self.host.doc, p, 2.0 / self.canvas.zoom.max(0.05))
                {
                    let o = self.host.doc.objects[i].clone();
                    self.state.fill = o.style.fill.clone();
                    self.state.stroke = o.style.stroke.clone();
                    self.state
                        .notify(format!("Picked fill from {}", o.name), true);
                } else {
                    self.state.notify("Nothing under the cursor", false);
                }
            }
            return;
        }

        // ---- knife
        if self.state.tool == Tool::Knife {
            if response.clicked() {
                let tol = 4.0 / self.canvas.zoom.max(0.05);
                let mut cut = false;
                for i in (0..self.host.doc.objects.len()).rev() {
                    if self.host.doc.objects[i].locked || !self.host.doc.objects[i].visible {
                        continue;
                    }
                    let mut o = self.host.doc.objects[i].clone();
                    if crate::ops::cut_at(&mut o, p, tol) {
                        self.checkpoint("Cut Path");
                        self.host.doc.objects[i] = o;
                        self.touch();
                        self.state.notify("Cut path", true);
                        cut = true;
                        break;
                    }
                }
                if !cut {
                    self.state
                        .notify("Click on a closed path edge to cut it", false);
                }
            }
            return;
        }

        // ---- pen / pencil / brush path creation by clicking
        if self.state.tool == Tool::Pen || self.state.tool == Tool::Curvature {
            if response.clicked() {
                // Close on the first anchor.
                if self.state.pen_points.len() >= 2 {
                    if let Some(first) = self.state.pen_points.first().copied() {
                        if first.dist(snapped) < 8.0 / self.canvas.zoom.max(0.05) {
                            self.finish_pen_path();
                            return;
                        }
                    }
                }
                self.state.pen_points.push(snapped);
            }
            return;
        }

        // ---- freehand tools
        if self.state.tool == Tool::Pencil || self.state.tool == Tool::Brush {
            if response.drag_started() {
                self.state.gesture = Gesture::Freehand {
                    points: vec![snapped],
                };
            }
            if response.dragged() {
                if let Gesture::Freehand { points } = &mut self.state.gesture {
                    if points
                        .last()
                        .map(|l| l.dist(snapped) > 0.75)
                        .unwrap_or(true)
                    {
                        points.push(snapped);
                    }
                }
            }
            if response.drag_stopped() {
                if let Gesture::Freehand { points } = self.state.gesture.clone() {
                    if points.len() >= 2 {
                        self.checkpoint("Freehand Stroke");
                        let mut path = Path::new();
                        let mut sp = solis_geom::SubPath::start(points[0]);
                        for q in &points[1..] {
                            sp.line_to(*q);
                        }
                        path.subpaths.push(sp);
                        let name = if self.state.tool == Tool::Brush {
                            "Brush Stroke"
                        } else {
                            "Pencil Path"
                        };
                        let idx = self.add_object(name, path);
                        if self.state.tool == Tool::Brush {
                            self.host.doc.objects[idx].style.stroke.brush =
                                self.state.brush.clone();
                            if !self.host.doc.objects[idx].style.stroke.is_visible() {
                                self.host.doc.objects[idx].style.stroke.width = 6.0;
                                self.host.doc.objects[idx].style.stroke.paint =
                                    PaintStyle::Solid(Rgba8::BLACK);
                            }
                        }
                        // Slight simplification keeps the node count reasonable.
                        solis_geom::stroke::simplify(&mut self.host.doc.objects[idx].path);
                        self.after_edit(&format!("{name} created"));
                    }
                    self.state.gesture = Gesture::None;
                }
            }
            return;
        }

        // ---- selection tool and direct selection
        self.select_tool_input(ui, response, p, snapped, alt, doc_w, doc_h);
    }

    fn select_tool_input(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        p: Point,
        snapped: Point,
        alt: bool,
        doc_w: u32,
        doc_h: u32,
    ) {
        let _ = (ui, doc_w, doc_h, p);
        let tol = 4.0 / self.canvas.zoom.max(0.05);
        let handle_hit = self.hit_selection_handle(snapped, tol);

        if response.drag_started() {
            self.drag_start = Some(snapped);
            if self.state.tool == Tool::Select {
                if let Some(handle) = handle_hit {
                    self.checkpoint("Transform");
                    if handle == 8 {
                        // Rotate handle.
                        let b = crate::ops::selection_bounds(&self.host.doc);
                        if let Some(b) = b {
                            let c = b.center();
                            let a0 = (snapped.y - c.y).atan2(snapped.x - c.x);
                            self.state.gesture = Gesture::Rotate {
                                center: c,
                                start_angle: a0,
                            };
                        }
                    } else {
                        let b = crate::ops::selection_bounds(&self.host.doc)
                            .unwrap_or_else(|| GRect::new(0.0, 0.0, 1.0, 1.0));
                        self.state.gesture = Gesture::Scale {
                            pivot: pivot_for(handle, b),
                            start: snapped,
                            handle,
                        };
                        self.scale_start_bounds = Some(b);
                    }
                    return;
                }
                if let Some(i) = crate::ops::object_at(&self.host.doc, snapped, tol) {
                    let id = self.host.doc.objects[i].id;
                    if self.modifiers_shift {
                        if self.host.doc.selection.contains(&id) {
                            self.host.doc.selection.retain(|s| *s != id);
                        } else {
                            self.host.doc.selection.push(id);
                        }
                    } else if !self.host.doc.selection.contains(&id) {
                        self.host.doc.select_only(id);
                    } else {
                        self.host.doc.active_object = i;
                    }
                    if alt {
                        self.checkpoint("Duplicate");
                        self.host.doc.duplicate_selected();
                        self.state.drag_copy = true;
                        self.after_edit("Duplicated while dragging");
                    } else {
                        self.checkpoint("Move");
                    }
                    self.state.gesture = Gesture::Move { last: snapped };
                } else {
                    if !self.modifiers_shift {
                        self.host.doc.clear_selection();
                    }
                    self.state.gesture = Gesture::Marquee {
                        start: snapped,
                        current: snapped,
                    };
                }
            } else {
                // Direct selection: pick the nearest anchor of the active path.
                if let Some((idx, sub, verb)) = self.nearest_anchor(snapped, tol) {
                    self.host.doc.active_object = idx;
                    self.host.doc.selection = vec![self.host.doc.objects[idx].id];
                    self.drag_anchor = Some((idx, sub, verb));
                    self.checkpoint("Move Anchor");
                }
            }
        }

        if response.dragged() {
            match self.state.gesture.clone() {
                Gesture::Move { last } => {
                    let d = snapped.sub(last);
                    crate::ops::nudge(&mut self.host.doc, d.x, d.y);
                    self.state.gesture = Gesture::Move { last: snapped };
                    self.state.snap_hint = Some(format!("Δ {:.1}, {:.1}", d.x, d.y));
                    self.touch();
                }
                Gesture::Marquee { start, .. } => {
                    self.state.gesture = Gesture::Marquee {
                        start,
                        current: snapped,
                    };
                }
                Gesture::Scale {
                    pivot,
                    start,
                    handle,
                } => {
                    let b0 = self
                        .scale_start_bounds
                        .unwrap_or(GRect::new(0.0, 0.0, 1.0, 1.0));
                    let (sx, sy) = scale_factors(handle, pivot, start, snapped, b0);
                    crate::ops::scale_selection(&mut self.host.doc, pivot, sx, sy);
                    self.state.gesture = Gesture::Scale {
                        pivot,
                        start: snapped,
                        handle,
                    };
                    self.touch();
                }
                Gesture::Rotate {
                    center,
                    start_angle,
                } => {
                    let a = (snapped.y - center.y).atan2(snapped.x - center.x);
                    let delta = a - start_angle;
                    crate::ops::rotate_selection(&mut self.host.doc, center, delta);
                    self.state.gesture = Gesture::Rotate {
                        center,
                        start_angle: a,
                    };
                    self.state.snap_hint = Some(format!("{:.1}°", delta.to_degrees()));
                    self.touch();
                }
                _ => {}
            }
            if let Some((idx, sub, verb)) = self.drag_anchor {
                self.move_anchor(idx, sub, verb, snapped);
                self.touch();
            }
        }

        if response.drag_stopped() {
            match self.state.gesture.clone() {
                Gesture::Marquee { start, current } => {
                    let r = GRect::from_points(start, current);
                    let ids = crate::ops::objects_in_rect(&self.host.doc, r, self.modifiers_shift);
                    for id in ids {
                        if !self.host.doc.selection.contains(&id) {
                            self.host.doc.selection.push(id);
                        }
                    }
                    self.state.notify(
                        format!("{} object(s) selected", self.host.doc.selection.len()),
                        true,
                    );
                }
                Gesture::Move { .. } => {
                    self.state.drag_copy = false;
                }
                _ => {}
            }
            self.state.gesture = Gesture::None;
            self.drag_anchor = None;
            self.drag_start = None;
            self.scale_start_bounds = None;
        }

        // Plain click on empty canvas clears the selection (already done above).
        let _ = alt;
    }

    // ------------------------------------------------------------- helpers

    /// Handle index 0..=7 for the eight bbox handles, 8 for rotate. None if no hit.
    fn hit_selection_handle(&self, p: Point, tol: f32) -> Option<u8> {
        if !self.state.show_bbox {
            return None;
        }
        let b = crate::ops::selection_bounds(&self.host.doc)?;
        let handles = [
            (b.x, b.y),
            (b.center().x, b.y),
            (b.max_x(), b.y),
            (b.max_x(), b.center().y),
            (b.max_x(), b.max_y()),
            (b.center().x, b.max_y()),
            (b.x, b.max_y()),
            (b.x, b.center().y),
        ];
        for (i, (x, y)) in handles.iter().enumerate() {
            if Point::new(*x, *y).dist(p) <= tol.max(4.0) {
                return Some(i as u8);
            }
        }
        let rot = Point::new(b.center().x, b.y - 28.0 / self.canvas.zoom.max(0.05));
        if rot.dist(p) <= tol.max(6.0) {
            return Some(8);
        }
        None
    }

    /// Nearest anchor (origin or verb end point) on any visible object.
    fn nearest_anchor(&self, p: Point, tol: f32) -> Option<(usize, usize, usize)> {
        let mut best: Option<(usize, usize, usize, f32)> = None;
        for (oi, o) in self.host.doc.objects.iter().enumerate() {
            if !o.visible || o.locked {
                continue;
            }
            let path = o.world_path();
            for (si, sp) in path.subpaths.iter().enumerate() {
                let d = sp.origin.dist(p);
                if d <= tol && best.map(|b| d < b.3).unwrap_or(true) {
                    best = Some((oi, si, usize::MAX, d));
                }
                for (vi, v) in sp.verbs.iter().enumerate() {
                    let d = v.p3().dist(p);
                    if d <= tol && best.map(|b| d < b.3).unwrap_or(true) {
                        best = Some((oi, si, vi, d));
                    }
                }
            }
        }
        best.map(|(a, b, c, _)| (a, b, c))
    }

    /// Move the dragged anchor, adjusting the adjacent segments' endpoints.
    fn move_anchor(&mut self, idx: usize, sub: usize, verb: usize, to: Point) {
        let Some(o) = self.host.doc.objects.get_mut(idx) else {
            return;
        };
        let inv = o.transform.invert().unwrap_or(Affine::IDENTITY);
        let local = inv.apply(to);
        let Some(sp) = o.path.subpaths.get_mut(sub) else {
            return;
        };
        if verb == usize::MAX {
            // Move the subpath origin; the first verb's start follows automatically
            // because verbs store absolute coordinates, so patch verb 0 too.
            sp.origin = local;
            if let Some(v0) = sp.verbs.first_mut() {
                v0.start = (local.x, local.y);
            }
        } else {
            // Move the end point of `verb` (and the start of the next one).
            if let Some(v) = sp.verbs.get_mut(verb) {
                v.end = (local.x, local.y);
            }
            if let Some(next) = sp.verbs.get_mut(verb + 1) {
                next.start = (local.x, local.y);
            }
        }
        o.live = None;
    }

    /// Finish a drag that ended outside the canvas.
    fn finish_gesture(&mut self, _ui: &mut egui::Ui, doc_w: u32, doc_h: u32) {
        let _ = (doc_w, doc_h);
        self.state.gesture = Gesture::None;
        self.drag_anchor = None;
        self.drag_start = None;
        self.scale_start_bounds = None;
    }
}

/// Pivot point for a scale handle (the opposite corner/edge midpoint).
fn pivot_for(handle: u8, b: GRect) -> Point {
    match handle {
        0 => Point::new(b.max_x(), b.max_y()),
        1 => Point::new(b.center().x, b.max_y()),
        2 => Point::new(b.x, b.max_y()),
        3 => Point::new(b.x, b.center().y),
        4 => Point::new(b.x, b.y),
        5 => Point::new(b.center().x, b.y),
        6 => Point::new(b.max_x(), b.y),
        _ => Point::new(b.max_x(), b.center().y),
    }
}

/// Scale factors for a dragged handle, computed from the ratio of distances to
/// the pivot. Non-axis handles scale both axes.
fn scale_factors(handle: u8, pivot: Point, start: Point, current: Point, b0: GRect) -> (f32, f32) {
    let d0 = start.sub(pivot);
    let d1 = current.sub(pivot);
    let (mut sx, mut sy) = (1.0f32, 1.0f32);
    let horizontal_edge = matches!(handle, 1 | 5);
    let vertical_edge = matches!(handle, 3 | 7);
    if horizontal_edge {
        let base = if b0.h.abs() > 1e-6 { d0.y / b0.h } else { 1.0 };
        sy = if base.abs() > 1e-4 {
            d1.y / b0.h / base
        } else {
            1.0
        };
    } else if vertical_edge {
        let base = if b0.w.abs() > 1e-6 { d0.x / b0.w } else { 1.0 };
        sx = if base.abs() > 1e-4 {
            d1.x / b0.w / base
        } else {
            1.0
        };
    } else {
        if d0.x.abs() > 1e-4 {
            sx = d1.x / d0.x;
        }
        if d0.y.abs() > 1e-4 {
            sy = d1.y / d0.y;
        }
    }
    // Guard against degenerate/zero scales which would flatten the artwork.
    (clamp_scale(sx), clamp_scale(sy))
}

fn clamp_scale(v: f32) -> f32 {
    if !v.is_finite() {
        return 1.0;
    }
    // Keep a tiny sliver instead of a hard zero so the object cannot vanish.
    v.clamp(-1e3, 1e3).abs().max(0.002).copysign(v)
}

/// Build a simple path from a polyline of document points.
pub(crate) fn polyline_path(points: &[Point], close: bool) -> Path {
    let mut path = Path::new();
    if points.is_empty() {
        return path;
    }
    let mut sp = solis_geom::SubPath::start(points[0]);
    for p in &points[1..] {
        sp.line_to(*p);
    }
    if close {
        sp.close();
    }
    path.subpaths.push(sp);
    path
}

/// Bind a live shape to a fresh object; used by the canvas and menu actions.
impl VectorApp {
    pub(crate) fn add_live_shape_pub(&mut self, live: LiveShape) {
        let path = live.to_path();
        let name = live.kind_name();
        let idx = self.add_object(name, path);
        self.host.doc.objects[idx].live = Some(live);
        let id = self.host.doc.objects[idx].id;
        self.host.doc.select_only(id);
        self.after_edit(&format!("Added {name}"));
    }

    /// A demo illustration for the sample document.
    pub(crate) fn add_demo_object(&mut self) -> usize {
        let ab = self.host.doc.artboard().rect();
        let o = VectorObject::new(
            0,
            "Frame",
            Path::rect(GRect::new(
                ab.x + 40.0,
                ab.y + 40.0,
                ab.w - 80.0,
                ab.h - 80.0,
            )),
        );
        let mut o = o;
        o.style = doc::FillStroke::stroked(Rgba8::new(30, 30, 30, 255), 2.0);
        self.host.doc.insert(o, true)
    }
}
