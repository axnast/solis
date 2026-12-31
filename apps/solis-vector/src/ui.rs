//! Solis Vector application shell: state wiring, menus, shortcuts, action dispatch
//! and the frame loop. Panels live in `panels.rs`, dialogs in `dialogs.rs`, and the
//! central canvas + tool input in `canvas_ui.rs`.

use crate::doc::{Document, FillStroke, LiveShape, VectorObject};
use crate::state::{self, CanvasState, Prefs, Tool, DOC_EXT};
use crate::{fileio, ops, text};
use solis_color::Rgba8;
use solis_geom::{Path, Point, Rect};
use solis_ui::canvas::CanvasView;
use solis_ui::histogram::Histogram;
use solis_ui::project::{self, ProjectHost};
use solis_ui::shell::{AppShell, MenuItem, MenuSpec, ShellAction};
use solis_ui::theme::Theme;
use std::path::PathBuf;
use std::sync::Arc;

/// Which modal dialog is open, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialog {
    None,
    NewDocument,
    DocumentSetup,
    Export,
    ExportSvg,
    ExportPdf,
    Preferences,
    Gradients,
    TextEdit,
    BrushLibrary,
}

/// The application state owned by eframe.
pub struct VectorApp {
    pub(crate) host: ProjectHost<Document>,
    pub(crate) state: CanvasState,
    pub(crate) shell: AppShell,
    pub(crate) prefs: Prefs,
    pub(crate) canvas: CanvasView,
    pub(crate) histogram: Histogram,
    pub(crate) fonts: Option<Arc<solis_text::FontDatabase>>,
    pub(crate) glyphs: solis_text::GlyphCache,
    /// Navigator preview texture and the key it was uploaded for.
    pub(crate) navigator_tex: Option<egui::TextureHandle>,
    pub(crate) navigator_key: Option<(u64, u32, u32)>,
    pub(crate) navigator_revision: u64,

    pub(crate) dialog: Dialog,
    pub(crate) new_w: f32,
    pub(crate) new_h: f32,
    pub(crate) preset_index: usize,
    pub(crate) export_path: String,
    pub(crate) export_format: solis_image::codec::Format,
    pub(crate) export_quality: u8,
    pub(crate) export_scale: f32,
    /// Text being edited in the TextEdit dialog, with the target object id.
    pub(crate) text_buffer: String,
    pub(crate) text_target: Option<u64>,
    pub(crate) text_on_path: bool,
    /// Clipboard for "Paste Style".
    pub(crate) style_clipboard: Option<FillStroke>,
    /// Clipboard for copy/paste of whole objects.
    pub(crate) object_clipboard: Vec<VectorObject>,
    /// Accessed artboard index shared by panels.
    pub(crate) initialized: bool,
    pub(crate) fps: f32,
    pub(crate) last_frame_ms: u64,
    pub(crate) show_limitations: bool,
    /// Pending gradient edit target within the dialog.
    pub(crate) grad_stop: usize,
    /// Modifier state sampled at the start of a canvas frame.
    pub(crate) modifiers_shift: bool,
    /// Where the current drag started (document space).
    pub(crate) drag_start: Option<Point>,
    /// Anchor currently being dragged: (object index, subpath, verb or usize::MAX for origin).
    pub(crate) drag_anchor: Option<(usize, usize, usize)>,
    /// Selection bounds at the start of a scale gesture.
    pub(crate) scale_start_bounds: Option<Rect>,
}

impl VectorApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_context(&cc.egui_ctx)
    }

    /// Build against a bare context so a headless test can drive the real app.
    pub fn with_context(ctx: &egui::Context) -> Self {
        let host: ProjectHost<Document> = ProjectHost::new(state::APP_NAME, DOC_EXT);
        let prefs = Prefs::from_settings(&host.settings);
        let mut shell = AppShell::new(state::APP_NAME, state::APP_VERSION).with_brand("vector");
        shell.set_help(state::help_entries());
        install_menus(&mut shell);
        Theme::Dark.apply(ctx);

        let mut canvas = CanvasView::new();
        canvas.checkerboard = true;

        Self {
            host,
            state: CanvasState::default(),
            shell,
            prefs,
            canvas,
            histogram: Histogram::default(),
            fonts: None,
            glyphs: solis_text::GlyphCache::new(512),
            navigator_tex: None,
            navigator_key: None,
            navigator_revision: 1,
            dialog: Dialog::None,
            new_w: 800.0,
            new_h: 600.0,
            preset_index: 0,
            export_path: String::new(),
            export_format: solis_image::codec::Format::Png,
            export_quality: 92,
            export_scale: 1.0,
            text_buffer: String::new(),
            text_target: None,
            text_on_path: false,
            style_clipboard: None,
            object_clipboard: Vec::new(),
            initialized: false,
            fps: 60.0,
            last_frame_ms: 0,
            show_limitations: false,
            grad_stop: 0,
            modifiers_shift: false,
            drag_start: None,
            drag_anchor: None,
            scale_start_bounds: None,
        }
    }

    pub(crate) fn initialize(&mut self, ctx: &egui::Context) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        let db = solis_text::FontDatabase::load_system();
        self.shell.status = format!("{} font families", db.len());
        self.fonts = Some(Arc::new(db));
        if let Some(p) = self.host.pending_recovery().last().cloned() {
            if let Ok(doc) = self.host.autosave.load::<Document>(&p) {
                self.host.doc = doc;
                self.host.dirty = true;
                self.state.notify("Recovered autosaved document", true);
            }
            let _ = self.host.autosave.clear(&self.host.session_id);
        }
        self.state.touch();
        self.refresh_histogram(ctx);
    }

    pub(crate) fn fonts_ref(&self) -> Option<&solis_text::FontDatabase> {
        self.fonts.as_deref()
    }

    // ------------------------------------------------------------ state helpers

    pub(crate) fn checkpoint(&mut self, label: &str) {
        let bytes = doc_bytes(&self.host.doc);
        self.host.checkpoint(label, bytes);
    }

    pub(crate) fn touch(&mut self) {
        self.state.touch();
        self.host.dirty = true;
    }

    pub(crate) fn after_edit(&mut self, msg: &str) {
        self.touch();
        self.state.notify(msg, true);
    }

    pub(crate) fn refresh_histogram(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.proof().cloned() {
            self.histogram.set_surface(&s);
        }
        ctx.request_repaint();
    }

    pub(crate) fn artboard_rect(&self) -> Rect {
        self.host.doc.artboard().rect()
    }

    /// The scale (device pixels per document unit) for the current zoom.
    pub(crate) fn device_scale(&self) -> f32 {
        self.canvas.zoom.clamp(0.02, 8.0)
    }

    /// Rebuild the cached proof when the revision or device scale changed.
    pub(crate) fn rebuild_proof(&mut self) {
        let scale = self.device_scale();
        let needs = match &self.state.proof {
            Some((rev, s, _)) => *rev != self.state.revision || (*s - scale).abs() > 0.01,
            None => true,
        };
        if !needs {
            return;
        }
        self.host.maybe_autosave();
        let t0 = state::now_ms();
        let proof = {
            let fonts = self.fonts.clone();
            crate::render::render_document(
                &self.host.doc,
                fonts.as_deref(),
                &mut self.glyphs,
                scale,
                self.prefs.show_artboard_bg,
            )
        };
        self.state.last_composite_ms = state::now_ms().saturating_sub(t0);
        self.state.proof = Some((self.state.revision, scale, proof.surface));
        self.navigator_revision = self.navigator_revision.wrapping_add(1);
        self.refresh_histogram_light();
    }

    /// Update the histogram from the current proof without requesting a repaint.
    pub(crate) fn refresh_histogram_light(&mut self) {
        if let Some(s) = self.proof().cloned() {
            self.histogram.set_surface(&s);
        }
    }

    pub(crate) fn proof(&self) -> Option<&solis_image::Surface> {
        self.state.proof.as_ref().map(|(_, _, s)| s)
    }

    /// Create an object from the current fill/stroke and insert it.
    pub(crate) fn add_object(&mut self, name: &str, path: Path) -> usize {
        let id = self.host.doc.alloc_id();
        let mut obj = VectorObject::new(id, name, path);
        obj.style = current_style(&self.state);
        self.host.doc.insert(obj, true)
    }

    fn add_live_shape(&mut self, live: LiveShape) {
        self.add_live_shape_pub(live);
    }

    // ---------------------------------------------------------------- dispatch

    pub(crate) fn dispatch(&mut self, key: &str, ctx: &egui::Context) -> bool {
        match key {
            // ---- File
            "file.new" => {
                self.new_w = 800.0;
                self.new_h = 600.0;
                self.dialog = Dialog::NewDocument;
            }
            "file.setup" => self.dialog = Dialog::DocumentSetup,
            "file.export.svg" => {
                let name = default_export_stem(&self.host);
                self.export_path = format!("{name}.svg");
                self.dialog = Dialog::ExportSvg;
            }
            "file.export.pdf" => {
                let name = default_export_stem(&self.host);
                self.export_path = format!("{name}.pdf");
                self.dialog = Dialog::ExportPdf;
            }
            "file.export.raster" => {
                self.export_path = format!("{}.png", default_export_stem(&self.host));
                self.export_scale = self.prefs.export_scale;
                self.export_quality = self.prefs.export_quality;
                self.dialog = Dialog::Export;
            }
            "file.preferences" => self.dialog = Dialog::Preferences,
            "file.revert" => {
                if let Some(p) = self.host.path.clone() {
                    if let Ok(d) = fileio::read_file(&p) {
                        self.checkpoint("Revert");
                        self.host.doc = d;
                        self.state.fit_pending = true;
                        self.after_edit("Reverted to saved file");
                    }
                }
            }

            // ---- Object
            "obj.delete" => {
                self.checkpoint("Delete");
                let n = self.host.doc.remove_selected();
                self.after_edit(&format!("Deleted {n} object(s)"));
            }
            "obj.duplicate" => {
                self.checkpoint("Duplicate");
                let n = self.host.doc.duplicate_selected();
                self.after_edit(&format!("Duplicated {n} object(s)"));
            }
            "obj.copy" => {
                self.object_clipboard = self
                    .host
                    .doc
                    .selection_objects()
                    .into_iter()
                    .cloned()
                    .collect();
                if self.object_clipboard.is_empty() {
                    if let Some(o) = self.host.doc.active() {
                        self.object_clipboard = vec![o.clone()];
                    }
                }
                self.state.notify(
                    format!("Copied {} object(s)", self.object_clipboard.len()),
                    true,
                );
            }
            "obj.cut" => {
                self.object_clipboard = self
                    .host
                    .doc
                    .selection_objects()
                    .into_iter()
                    .cloned()
                    .collect();
                self.checkpoint("Cut");
                self.host.doc.remove_selected();
                self.after_edit("Cut");
            }
            "obj.paste" => {
                if self.object_clipboard.is_empty() {
                    self.state.notify("Clipboard is empty", false);
                } else {
                    self.checkpoint("Paste");
                    let mut n = 0;
                    self.host.doc.clear_selection();
                    for o in self.object_clipboard.clone() {
                        let mut c = o;
                        c.id = 0;
                        c.transform = c.transform.then(solis_geom::Affine::translate(12.0, 12.0));
                        c.name = format!("{} copy", c.name);
                        let idx = self.host.doc.insert(c, true);
                        let id = self.host.doc.objects[idx].id;
                        self.host.doc.selection.push(id);
                        n += 1;
                    }
                    self.after_edit(&format!("Pasted {n} object(s)"));
                }
            }
            "obj.paste.style" => {
                if let Some(s) = self.style_clipboard.clone() {
                    let n = ops::paste_style(&mut self.host.doc, &s);
                    self.after_edit(&format!("Pasted style on {n} object(s)"));
                } else {
                    self.state
                        .notify("Copy a style first (Object > Copy Style)", false);
                }
            }
            "obj.copy.style" => {
                if let Some(o) = self.host.doc.active() {
                    self.style_clipboard = Some(o.style.clone());
                    self.state.notify("Style copied", true);
                }
            }
            "obj.group" => {
                if self.host.doc.selected_ids().len() < 2 {
                    self.state.notify("Select two or more objects", false);
                } else {
                    self.checkpoint("Group");
                    let n = self.host.doc.groups.len() + 1;
                    if ops::group_selection(&mut self.host.doc, &format!("Group {n}")).is_some() {
                        self.after_edit("Grouped");
                    } else {
                        self.state.notify("Select two or more objects", false);
                    }
                }
            }
            "obj.ungroup" => {
                self.checkpoint("Ungroup");
                let n = ops::ungroup_selection(&mut self.host.doc);
                self.after_edit(&format!("Ungrouped ({n} group(s) removed)"));
            }
            "obj.front" => {
                self.checkpoint("Bring to Front");
                ops::arrange(&mut self.host.doc, true);
                self.after_edit("Brought to front");
            }
            "obj.back" => {
                self.checkpoint("Send to Back");
                ops::arrange(&mut self.host.doc, false);
                self.after_edit("Sent to back");
            }
            "obj.outline_stroke" => {
                self.checkpoint("Outline Stroke");
                let ids = self.host.doc.selected_ids();
                let mut n = 0;
                for o in self
                    .host
                    .doc
                    .objects
                    .iter_mut()
                    .filter(|o| ids.contains(&o.id))
                {
                    if ops::outline_stroke(o) {
                        n += 1;
                    }
                }
                if n > 0 {
                    self.after_edit(&format!("Outlined stroke on {n} object(s)"));
                } else {
                    self.state.notify("No visible stroke to outline", false);
                }
            }
            "obj.expand_brush" => {
                self.checkpoint("Expand Brush");
                let ids = self.host.doc.selected_ids();
                let mut n = 0;
                for o in self
                    .host
                    .doc
                    .objects
                    .iter_mut()
                    .filter(|o| ids.contains(&o.id))
                {
                    if ops::expand_brush(o) {
                        n += 1;
                    }
                }
                if n > 0 {
                    self.after_edit(&format!("Expanded {n} brush stroke(s)"));
                } else {
                    self.state.notify("No brush stroke selected", false);
                }
            }
            "obj.apply_dashes" => {
                self.checkpoint("Expand Dashes");
                let ids = self.host.doc.selected_ids();
                let mut n = 0;
                for o in self
                    .host
                    .doc
                    .objects
                    .iter_mut()
                    .filter(|o| ids.contains(&o.id))
                {
                    if ops::apply_dashes(o) {
                        n += 1;
                    }
                }
                if n > 0 {
                    self.after_edit(&format!("Expanded dashes on {n} object(s)"));
                } else {
                    self.state.notify("No dashed stroke selected", false);
                }
            }
            "obj.release_shape" => {
                self.checkpoint("Release Live Shape");
                let ids = self.host.doc.selected_ids();
                let mut n = 0;
                for o in self
                    .host
                    .doc
                    .objects
                    .iter_mut()
                    .filter(|o| ids.contains(&o.id))
                {
                    if ops::release_live_shape(o) {
                        n += 1;
                    }
                }
                self.after_edit(&format!("Released {n} live shape(s)"));
            }
            "obj.flip.h" => {
                self.checkpoint("Flip Horizontal");
                ops::flip_selection(&mut self.host.doc, true);
                self.after_edit("Flipped horizontally");
            }
            "obj.flip.v" => {
                self.checkpoint("Flip Vertical");
                ops::flip_selection(&mut self.host.doc, false);
                self.after_edit("Flipped vertically");
            }
            "obj.rotate.cw" => {
                self.checkpoint("Rotate 90 CW");
                if let Some(b) = ops::selection_bounds(&self.host.doc) {
                    ops::rotate_selection(
                        &mut self.host.doc,
                        b.center(),
                        std::f32::consts::FRAC_PI_2,
                    );
                    self.after_edit("Rotated 90° clockwise");
                }
            }
            "obj.rotate.ccw" => {
                self.checkpoint("Rotate 90 CCW");
                if let Some(b) = ops::selection_bounds(&self.host.doc) {
                    ops::rotate_selection(
                        &mut self.host.doc,
                        b.center(),
                        -std::f32::consts::FRAC_PI_2,
                    );
                    self.after_edit("Rotated 90° counter-clockwise");
                }
            }
            "obj.text.on_path" => {
                self.checkpoint("Text on Path");
                if self.make_text_on_path() {
                    self.after_edit("Text placed on path");
                } else {
                    self.state.notify("Select a text object and a path", false);
                }
            }
            "obj.text.edit" => {
                if let Some(o) = self.host.doc.active() {
                    if let Some(t) = &o.text {
                        self.text_buffer = t.content.clone();
                        self.text_target = Some(o.id);
                        self.dialog = Dialog::TextEdit;
                    } else {
                        self.state.notify("Select a text object", false);
                    }
                }
            }

            // ---- Pathfinder
            "path.unite" => self.run_pathfinder(ops::Pathfinder::Unite),
            "path.subtract" => self.run_pathfinder(ops::Pathfinder::SubtractFront),
            "path.intersect" => self.run_pathfinder(ops::Pathfinder::Intersect),
            "path.exclude" => self.run_pathfinder(ops::Pathfinder::Exclude),
            "path.divide" => self.run_pathfinder(ops::Pathfinder::Divide),

            // ---- Align
            "align.left" => self.run_align(ops::Align::Left),
            "align.centerh" => self.run_align(ops::Align::CenterH),
            "align.right" => self.run_align(ops::Align::Right),
            "align.top" => self.run_align(ops::Align::Top),
            "align.centerv" => self.run_align(ops::Align::CenterV),
            "align.bottom" => self.run_align(ops::Align::Bottom),
            "align.distribute.h" => {
                self.checkpoint("Distribute Horizontally");
                let n = ops::distribute(&mut self.host.doc, true);
                self.after_edit(&format!("Distributed {n} object(s)"));
            }
            "align.distribute.v" => {
                self.checkpoint("Distribute Vertically");
                let n = ops::distribute(&mut self.host.doc, false);
                self.after_edit(&format!("Distributed {n} object(s)"));
            }

            // ---- Select
            "select.all" => {
                self.host.doc.select_all();
                self.state.notify("Selected all", true);
            }
            "select.none" => {
                self.host.doc.clear_selection();
                self.state.notify("Deselected", true);
            }
            "select.gradients" => self.dialog = Dialog::Gradients,
            "select.brush" => self.dialog = Dialog::BrushLibrary,

            // ---- View
            "view.fit" => self.state.fit_pending = true,
            "view.100" => {
                self.canvas.zoom = 1.0;
                self.canvas.pan = egui::Vec2::ZERO;
            }
            "view.rulers" => self.prefs.rulers = !self.prefs.rulers,
            "view.guides" => self.prefs.show_guides = !self.prefs.show_guides,
            "view.artboard_bg" => {
                self.prefs.show_artboard_bg = !self.prefs.show_artboard_bg;
                self.state.touch();
            }
            "help.limitations" => self.show_limitations = true,

            // ---- Shapes
            "shape.rect" => self.set_tool(Tool::Rect),
            "shape.ellipse" => self.set_tool(Tool::Ellipse),
            "shape.polygon" => self.set_tool(Tool::Polygon),
            "shape.star" => self.set_tool(Tool::Star),
            "shape.line" => self.set_tool(Tool::Line),
            "shape.spiral" => self.set_tool(Tool::Spiral),
            "shape.arc" => self.set_tool(Tool::Arc),
            "tool.pen" => self.set_tool(Tool::Pen),
            "tool.pencil" => self.set_tool(Tool::Pencil),
            "tool.brush" => self.set_tool(Tool::Brush),
            "tool.text" => self.set_tool(Tool::Text),
            "tool.knife" => self.set_tool(Tool::Knife),
            "tool.eyedropper" => self.set_tool(Tool::Eyedropper),

            // ---- Demo content
            "file.sample" => {
                self.checkpoint("Load Sample");
                self.host.doc = fileio::starter_document();
                self.host.path = None;
                self.state.fit_pending = true;
                self.after_edit("Loaded sample illustration");
            }
            _ => return false,
        }
        let _ = ctx;
        true
    }

    fn run_pathfinder(&mut self, op: ops::Pathfinder) {
        self.checkpoint(op.name());
        match ops::pathfinder(&mut self.host.doc, op) {
            ops::CombineResult::Ok => self.after_edit(&format!("{} applied", op.name())),
            ops::CombineResult::NotEnoughObjects => {
                self.host.undo();
                self.state
                    .notify("Select at least two unlocked objects", false);
            }
        }
    }

    fn run_align(&mut self, a: ops::Align) {
        self.checkpoint(a.name());
        let n = ops::align(&mut self.host.doc, a);
        if n > 0 {
            self.after_edit(&format!("{}: {n} object(s)", a.name()));
        } else {
            self.state.notify("Select two or more objects", false);
        }
    }

    /// Place the front-most text object along the path of the object below it.
    fn make_text_on_path(&mut self) -> bool {
        let mut text_idx = None;
        let mut path_idx = None;
        for (i, o) in self.host.doc.objects.iter().enumerate() {
            if o.text.is_some() && text_idx.is_none() {
                text_idx = Some(i);
            } else if o.text.is_none() && text_idx.is_some() && path_idx.is_none() {
                path_idx = Some(i);
            }
        }
        let (Some(ti), Some(pi)) = (text_idx, path_idx) else {
            // Fall back to the selection pair.
            let ids = self.host.doc.selected_ids();
            let mut t = None;
            let mut p = None;
            for id in ids {
                if let Some(i) = self.host.doc.objects.iter().position(|o| o.id == id) {
                    if self.host.doc.objects[i].text.is_some() {
                        t = Some(i);
                    } else {
                        p = Some(i);
                    }
                }
            }
            let (Some(ti), Some(pi)) = (t, p) else {
                return false;
            };
            return self.apply_text_on_path(ti, pi);
        };
        self.apply_text_on_path(ti, pi)
    }

    fn apply_text_on_path(&mut self, text_idx: usize, path_idx: usize) -> bool {
        let path = self.host.doc.objects[path_idx].world_path();
        let Some(text) = self.host.doc.objects[text_idx].text.clone() else {
            return false;
        };
        let fonts = self.fonts.clone();
        let baked = fonts.as_deref().and_then(|f| {
            text::bake_on_path(f, &text.content, &text.style, &path, text.start_offset)
        });
        if let Some(p) = &baked {
            self.host.doc.objects[text_idx].path = p.clone();
            self.host.doc.objects[text_idx].transform = solis_geom::Affine::IDENTITY;
        }
        if let Some(t) = &mut self.host.doc.objects[text_idx].text {
            t.on_path = Some(path);
        }
        baked.is_some()
    }

    pub(crate) fn set_tool(&mut self, t: Tool) {
        if self.state.tool != t {
            self.state.gesture = state::Gesture::None;
            self.state.pen_points.clear();
            self.state.tool = t;
        }
    }

    pub(crate) fn new_document(&mut self, w: f32, h: f32) {
        self.checkpoint("New Document");
        self.host.doc = Document::new(w, h);
        self.host.path = None;
        self.state.fit_pending = true;
        self.state.proof = None;
        self.state
            .notify(format!("New {w:.0}×{h:.0} artboard"), true);
    }

    pub(crate) fn open_file(&mut self, path: &PathBuf) {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some(e) if e == DOC_EXT => match fileio::read_file(path) {
                Ok(doc) => {
                    self.checkpoint("Open");
                    self.host.doc = doc;
                    self.host.path = Some(path.clone());
                    self.state.fit_pending = true;
                    self.after_edit(&format!(
                        "Opened {}",
                        path.file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_default()
                    ));
                }
                Err(e) => self.state.notify(format!("Open failed: {e}"), false),
            },
            Some("svg") => {
                self.importer_hint("SVG import is not implemented in this build");
            }
            Some("ai") | Some("eps") => {
                self.importer_hint("AI/EPS import is not implemented in this build");
            }
            _ => {
                // Import a raster image as a placed object.
                match solis_image::codec::load(path) {
                    Ok(surf) => {
                        self.checkpoint("Place Image");
                        let w = (self.host.doc.width * 0.6).min(surf.width as f32);
                        let h = w * surf.height as f32 / surf.width.max(1) as f32;
                        let ab = self.host.doc.artboard().rect();
                        let path = Path::rect(Rect::new(
                            ab.x + (ab.w - w) * 0.5,
                            ab.y + (ab.h - h) * 0.5,
                            w,
                            h,
                        ));
                        let id = self.host.doc.alloc_id();
                        let mut obj = VectorObject::new(id, "Placed image", path);
                        obj.style = FillStroke::filled(Rgba8::new(200, 200, 200, 255));
                        // Raster content is not part of the vector model; the object holds
                        // its footprint so layout and export stay predictable.
                        self.host.doc.insert(obj, true);
                        self.after_edit(&format!(
                            "Placed {} × {} image as a frame (raster pixels are not embedded)",
                            surf.width, surf.height
                        ));
                    }
                    Err(e) => self.state.notify(format!("Unsupported file: {e}"), false),
                }
            }
        }
    }

    fn importer_hint(&mut self, msg: &str) {
        self.state.notify(msg, false);
    }

    pub(crate) fn save(&mut self) {
        let path = match self.host.path.clone() {
            Some(p) => p,
            None => {
                let Some(p) = project::pick_save(
                    "Save illustration",
                    &format!("Untitled.{DOC_EXT}"),
                    &[("Solis Vector", &[DOC_EXT])],
                ) else {
                    return;
                };
                p
            }
        };
        match fileio::write_file(&path, &self.host.doc) {
            Ok(()) => {
                self.host.path = Some(path.clone());
                self.host.dirty = false;
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                self.state.notify(
                    format!("Saved {} ({} KB)", path.display(), size / 1024),
                    true,
                );
            }
            Err(e) => self.state.notify(format!("Save failed: {e}"), false),
        }
    }

    pub(crate) fn save_as(&mut self) {
        let Some(p) = project::pick_save(
            "Save illustration as",
            &format!("Untitled.{DOC_EXT}"),
            &[("Solis Vector", &[DOC_EXT])],
        ) else {
            return;
        };
        match fileio::write_file(&p, &self.host.doc) {
            Ok(()) => {
                self.host.path = Some(p.clone());
                self.host.dirty = false;
                self.state.notify(format!("Saved {}", p.display()), true);
            }
            Err(e) => self.state.notify(format!("Save failed: {e}"), false),
        }
    }

    pub(crate) fn open_dialog(&mut self) {
        if let Some(p) = project::pick_open(
            "Open illustration",
            &[
                ("Solis Vector", &[DOC_EXT]),
                ("Images", &["png", "jpg", "jpeg", "tif", "tiff", "webp"]),
                ("All", &["*"]),
            ],
        ) {
            self.open_file(&p);
        }
    }

    pub(crate) fn run_export_svg(&mut self, path: PathBuf) {
        let svg = fileio::to_svg(&self.host.doc, self.prefs.show_artboard_bg);
        match std::fs::write(&path, svg.as_bytes()) {
            Ok(()) => {
                self.state.notify(
                    format!("Wrote {} ({} bytes)", path.display(), svg.len()),
                    true,
                );
                self.dialog = Dialog::None;
            }
            Err(e) => self.state.notify(format!("SVG export failed: {e}"), false),
        }
    }

    pub(crate) fn run_export_pdf(&mut self, path: PathBuf) {
        let fonts = self.fonts.clone();
        let bytes = fileio::to_pdf(&self.host.doc, fonts.as_deref(), &mut self.glyphs);
        if bytes.is_empty() {
            self.state.notify("PDF export produced no bytes", false);
            return;
        }
        match std::fs::write(&path, &bytes) {
            Ok(()) => {
                self.state.notify(
                    format!("Wrote {} ({} KB)", path.display(), bytes.len() / 1024),
                    true,
                );
                self.dialog = Dialog::None;
            }
            Err(e) => self.state.notify(format!("PDF export failed: {e}"), false),
        }
    }

    pub(crate) fn run_export_raster(&mut self, path: PathBuf, quality: u8, scale: f32) {
        let fonts = self.fonts.clone();
        match fileio::write_raster(
            &path,
            &self.host.doc,
            fonts.as_deref(),
            &mut self.glyphs,
            scale,
            quality,
        ) {
            Ok(()) => {
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                self.state.notify(
                    format!("Wrote {} ({} KB)", path.display(), size / 1024),
                    true,
                );
                self.dialog = Dialog::None;
            }
            Err(e) => self.state.notify(format!("Export failed: {e}"), false),
        }
    }

    // ---------------------------------------------------------------- keyboard

    pub(crate) fn global_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut tool: Option<Tool> = None;
        let mut undo = false;
        let mut redo = false;
        let mut nudge: Option<(f32, f32)> = None;
        let mut delete = false;
        let mut escape = false;
        let mut enter = false;
        let mut fit = false;
        let mut hundred = false;
        let mut select_all = false;
        let mut deselect = false;
        let mut group = false;
        let mut ungroup = false;
        ctx.input_mut(|i| {
            let shift = i.modifiers.shift;
            let cmd = i.modifiers.command;
            if !cmd {
                use egui::Key::*;
                let none = egui::Modifiers::NONE;
                if i.consume_key(none, V) {
                    tool = Some(Tool::Select);
                }
                if i.consume_key(none, A) {
                    tool = Some(Tool::DirectSelect);
                }
                if i.consume_key(none, P) {
                    tool = Some(Tool::Pen);
                }
                if i.consume_key(none, N) {
                    tool = Some(Tool::Pencil);
                }
                if i.consume_key(none, B) {
                    tool = Some(Tool::Brush);
                }
                if i.consume_key(none, T) {
                    tool = Some(Tool::Text);
                }
                if i.consume_key(none, M) {
                    tool = Some(Tool::Rect);
                }
                if i.consume_key(none, L) {
                    tool = Some(Tool::Ellipse);
                }
                if i.consume_key(none, U) {
                    tool = Some(if shift { Tool::Star } else { Tool::Polygon });
                }
                if i.consume_key(none, H) {
                    tool = Some(Tool::Hand);
                }
                if i.consume_key(none, Z) {
                    tool = Some(Tool::Zoom);
                }
                if i.consume_key(none, I) {
                    tool = Some(Tool::Eyedropper);
                }
                if i.consume_key(none, C) {
                    tool = Some(if shift { Tool::Knife } else { Tool::Arc });
                }
                if i.consume_key(none, Backslash) {
                    tool = Some(Tool::Line);
                }
                if i.consume_key(none, ArrowLeft) {
                    nudge = Some((if shift { -10.0 } else { -1.0 }, 0.0));
                }
                if i.consume_key(none, ArrowRight) {
                    nudge = Some((if shift { 10.0 } else { 1.0 }, 0.0));
                }
                if i.consume_key(none, ArrowUp) {
                    nudge = Some((0.0, if shift { -10.0 } else { -1.0 }));
                }
                if i.consume_key(none, ArrowDown) {
                    nudge = Some((0.0, if shift { 10.0 } else { 1.0 }));
                }
                if i.consume_key(none, Escape) {
                    escape = true;
                }
                if i.consume_key(none, Enter) {
                    enter = true;
                }
                if i.consume_key(none, Delete) || i.consume_key(none, Backspace) {
                    delete = true;
                }
            } else {
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z) {
                    undo = true;
                }
                if i.consume_key(
                    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                    egui::Key::Z,
                ) {
                    redo = true;
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y) {
                    redo = true;
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num0) {
                    fit = true;
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num1) {
                    hundred = true;
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::A) {
                    select_all = true;
                }
                if i.consume_key(
                    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                    egui::Key::A,
                ) {
                    deselect = true;
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::G) {
                    group = true;
                }
                if i.consume_key(
                    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                    egui::Key::G,
                ) {
                    ungroup = true;
                }
            }
        });
        if let Some(t) = tool {
            self.set_tool(t);
        }
        if undo && self.host.undo() {
            self.state.touch();
            self.state.notify("Undo", true);
        }
        if redo && self.host.redo() {
            self.state.touch();
            self.state.notify("Redo", true);
        }
        if let Some((dx, dy)) = nudge {
            self.checkpoint("Nudge");
            ops::nudge(&mut self.host.doc, dx, dy);
            self.touch();
        }
        if delete {
            let _ = self.dispatch("obj.delete", ctx);
        }
        if escape {
            self.state.gesture = state::Gesture::None;
            self.state.pen_points.clear();
        }
        if enter {
            self.finish_pen_path();
        }
        if fit {
            self.state.fit_pending = true;
        }
        if hundred {
            self.canvas.zoom = 1.0;
            self.canvas.pan = egui::Vec2::ZERO;
        }
        if select_all {
            self.host.doc.select_all();
        }
        if deselect {
            self.host.doc.clear_selection();
        }
        if group {
            let _ = self.dispatch("obj.group", ctx);
        }
        if ungroup {
            let _ = self.dispatch("obj.ungroup", ctx);
        }
    }

    /// Turn accumulated pen clicks into a path object.
    pub(crate) fn finish_pen_path(&mut self) {
        if self.state.pen_points.len() < 2 {
            self.state.pen_points.clear();
            return;
        }
        let pts = std::mem::take(&mut self.state.pen_points);
        let mut path = Path::new();
        let mut sp = solis_geom::SubPath::start(pts[0]);
        for p in &pts[1..] {
            sp.line_to(*p);
        }
        if pts.len() > 2 && pts[0].dist(*pts.last().unwrap()) < 8.0 {
            sp.close();
        }
        path.subpaths.push(sp);
        self.add_object("Path", path);
        self.after_edit("Path created");
    }

    pub(crate) fn begin_frame(&mut self, ctx: &egui::Context) {
        self.initialize(ctx);
        let now = state::now_ms();
        if self.last_frame_ms > 0 {
            let dt = (now - self.last_frame_ms) as f32;
            if dt > 0.0 && dt < 1000.0 {
                self.fps = self.fps * 0.9 + (1000.0 / dt) * 0.1;
            }
        }
        self.last_frame_ms = now;
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(p) = dropped {
            self.open_file(&p);
        }
        // A transient notice (undo, snap hint, error) needs a couple of frames
        // to appear and then expire, but nothing here justifies a permanent
        // 60 Hz repaint. Ask for a wake-up only while something is in flight:
        // an active gesture, a pending fit, or a notice that will time out.
        let animating = !matches!(self.state.gesture, crate::state::Gesture::None)
            || self.state.fit_pending
            || self.state.notice_visible().is_some();
        if animating {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}

/// Bytes used by a document for undo accounting.
pub fn doc_bytes(doc: &Document) -> usize {
    let paths: usize = doc
        .objects
        .iter()
        .map(|o| {
            o.path
                .subpaths
                .iter()
                .map(|s| s.verbs.len() * 32 + 16)
                .sum::<usize>()
        })
        .sum();
    let text: usize = doc
        .objects
        .iter()
        .filter_map(|o| o.text.as_ref().map(|t| t.content.len()))
        .sum();
    paths + text + doc.objects.len() * 160 + 4096
}

/// Build the fill/stroke style used for new objects from the tool state.
pub fn current_style(state: &CanvasState) -> FillStroke {
    FillStroke {
        fill: state.fill.clone(),
        fill_disabled: !state.fill.is_visible(),
        stroke: state.stroke.clone(),
        opacity: 1.0,
        blend: "Normal".into(),
    }
}

fn install_menus(shell: &mut AppShell) {
    let custom =
        |label: &'static str, key: &str| MenuItem::new(label, ShellAction::Custom(key.to_string()));

    shell.add_menu(MenuSpec {
        title: "Object",
        items: vec![
            custom("Group", "obj.group").with_shortcut("Ctrl+G"),
            custom("Ungroup", "obj.ungroup")
                .with_shortcut("Ctrl+Shift+G")
                .separator(),
            custom("Bring to Front", "obj.front"),
            custom("Send to Back", "obj.back").separator(),
            custom("Copy Style", "obj.copy.style"),
            custom("Paste Style", "obj.paste.style").separator(),
            custom("Pathfinder: Unite", "path.unite"),
            custom("Pathfinder: Minus Front", "path.subtract"),
            custom("Pathfinder: Intersect", "path.intersect"),
            custom("Pathfinder: Exclude", "path.exclude"),
            custom("Pathfinder: Divide", "path.divide").separator(),
            custom("Outline Stroke", "obj.outline_stroke"),
            custom("Expand Brush", "obj.expand_brush"),
            custom("Expand Dashes", "obj.apply_dashes"),
            custom("Release Live Shape", "obj.release_shape").separator(),
            custom("Transform: Flip Horizontal", "obj.flip.h"),
            custom("Transform: Flip Vertical", "obj.flip.v"),
            custom("Transform: Rotate 90° CW", "obj.rotate.cw"),
            custom("Transform: Rotate 90° CCW", "obj.rotate.ccw").separator(),
            custom("Edit Text…", "obj.text.edit"),
            custom("Type on Path", "obj.text.on_path"),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Select",
        items: vec![
            custom("All", "select.all").with_shortcut("Ctrl+A"),
            custom("Deselect", "select.none")
                .with_shortcut("Ctrl+Shift+A")
                .separator(),
            custom("Gradients…", "select.gradients"),
            custom("Brushes…", "select.brush"),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Shapes",
        items: vec![
            custom("Rectangle", "shape.rect").with_shortcut("M"),
            custom("Ellipse", "shape.ellipse").with_shortcut("L"),
            custom("Polygon", "shape.polygon").with_shortcut("U"),
            custom("Star", "shape.star").with_shortcut("Shift+U"),
            custom("Line Segment", "shape.line").with_shortcut("\\"),
            custom("Arc", "shape.arc").with_shortcut("C"),
            custom("Spiral", "shape.spiral")
                .with_shortcut("Shift+S")
                .separator(),
            custom("Pen", "tool.pen").with_shortcut("P"),
            custom("Pencil", "tool.pencil").with_shortcut("N"),
            custom("Paintbrush", "tool.brush").with_shortcut("B"),
            custom("Type", "tool.text").with_shortcut("T"),
            custom("Knife", "tool.knife").with_shortcut("Shift+C"),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Align",
        items: vec![
            custom("Align Left", "align.left"),
            custom("Align Centre", "align.centerh"),
            custom("Align Right", "align.right").separator(),
            custom("Align Top", "align.top"),
            custom("Align Middle", "align.centerv"),
            custom("Align Bottom", "align.bottom").separator(),
            custom("Distribute Horizontally", "align.distribute.h"),
            custom("Distribute Vertically", "align.distribute.v"),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Extras",
        items: vec![
            custom("Document Setup…", "file.setup"),
            custom("Export SVG…", "file.export.svg"),
            custom("Export PDF…", "file.export.pdf"),
            custom("Export Raster…", "file.export.raster").separator(),
            custom("Load Sample Illustration", "file.sample"),
            custom("Revert to Saved", "file.revert").separator(),
            custom("Preferences…", "file.preferences"),
            custom("Known Limitations", "help.limitations"),
        ],
    });
}

/// Suggested export file stem based on the project path.
pub fn default_export_stem(host: &ProjectHost<Document>) -> String {
    host.path
        .as_ref()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| "Untitled".to_string())
}

impl eframe::App for VectorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame_ui(ui);
    }
}

impl VectorApp {
    /// One full frame; the body of eframe::App::ui without the Frame, so a
    /// headless test can run the real panels.
    pub fn frame_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.begin_frame(&ctx);

        let mut action: Option<ShellAction> = self.shell.poll_shortcuts(&ctx);
        egui::Panel::top("vec-menubar").show(ui, |ui| {
            if let Some(a) = self.shell.menu_bar(ui) {
                action = Some(a);
            }
        });
        self.global_keys(&ctx);
        if let Some(a) = action {
            self.handle_shell(a, &ctx);
        }

        egui::Panel::bottom("vec-status").show(ui, |ui| {
            self.status_bar(ui);
        });
        egui::Panel::top("vec-options").show(ui, |ui| {
            self.options_bar(ui);
        });
        egui::Panel::left("vec-tools")
            .resizable(true)
            .default_size(210.0)
            .show(ui, |ui| {
                self.left_panel(ui);
            });
        egui::Panel::right("vec-props")
            .resizable(true)
            .default_size(300.0)
            .show(ui, |ui| {
                self.right_panel(ui);
            });

        egui::CentralPanel::default().show(ui, |ui| {
            self.canvas_area(ui);
        });

        self.show_dialogs(&ctx);
        self.shell.windows(&ctx);
        self.finish_frame(&ctx);
    }
}

impl VectorApp {
    fn handle_shell(&mut self, action: ShellAction, ctx: &egui::Context) {
        if self.shell.handle_common(&action, ctx) {
            return;
        }
        match action {
            ShellAction::New => {
                self.new_w = 800.0;
                self.new_h = 600.0;
                self.dialog = Dialog::NewDocument;
            }
            ShellAction::Open => self.open_dialog(),
            ShellAction::Save => self.save(),
            ShellAction::SaveAs => self.save_as(),
            ShellAction::Import => self.open_dialog(),
            ShellAction::Export => {
                self.export_path = format!("{}.png", default_export_stem(&self.host));
                self.dialog = Dialog::Export;
            }
            ShellAction::Undo => {
                if self.host.undo() {
                    self.state.touch();
                    self.state.notify("Undo", true);
                }
            }
            ShellAction::Redo => {
                if self.host.redo() {
                    self.state.touch();
                    self.state.notify("Redo", true);
                }
            }
            ShellAction::Cut => {
                let _ = self.dispatch("obj.cut", ctx);
            }
            ShellAction::Copy => {
                let _ = self.dispatch("obj.copy", ctx);
            }
            ShellAction::Paste => {
                let _ = self.dispatch("obj.paste", ctx);
            }
            ShellAction::Delete => {
                let _ = self.dispatch("obj.delete", ctx);
            }
            ShellAction::SelectAll => {
                self.host.doc.select_all();
            }
            ShellAction::Deselect => {
                self.host.doc.clear_selection();
            }
            ShellAction::ZoomIn => self.canvas.zoom = (self.canvas.zoom * 1.25).min(32.0),
            ShellAction::ZoomOut => self.canvas.zoom = (self.canvas.zoom / 1.25).max(0.02),
            ShellAction::ZoomFit => self.state.fit_pending = true,
            ShellAction::Zoom100 => {
                self.canvas.zoom = 1.0;
                self.canvas.pan = egui::Vec2::ZERO;
            }
            ShellAction::Preferences => self.dialog = Dialog::Preferences,
            ShellAction::Custom(key) if !self.dispatch(&key, ctx) => {
                self.shell.status = format!("Action '{key}' is not available in this build");
            }
            _ => {}
        }
    }

    fn finish_frame(&mut self, ctx: &egui::Context) {
        let _ = ctx;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::PaintStyle;

    #[test]
    fn doc_bytes_grows_with_objects() {
        let mut d = Document::new(100.0, 100.0);
        let base = doc_bytes(&d);
        d.insert(
            VectorObject::new(0, "x", Path::rect(Rect::new(0.0, 0.0, 10.0, 10.0))),
            true,
        );
        assert!(doc_bytes(&d) > base);
    }

    #[test]
    fn current_style_reflects_state() {
        let mut st = CanvasState::default();
        st.fill = PaintStyle::None;
        let s = current_style(&st);
        assert!(s.fill_disabled);
        st.fill = PaintStyle::Solid(Rgba8::WHITE);
        let s = current_style(&st);
        assert!(s.has_fill());
    }

    #[test]
    fn default_export_stem_falls_back_to_untitled() {
        let host: ProjectHost<Document> = ProjectHost::new("Test", "x");
        assert_eq!(default_export_stem(&host), "Untitled");
    }
}
