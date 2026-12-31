//! Solis Canvas application shell: state wiring, menus, shortcuts and the frame loop.
//!
//! Panels live in [`crate::panels`], modal dialogs in [`crate::dialogs`]. This module owns
//! the document host, the compositing cache and the action dispatch table.

use crate::doc::{Document, Layer, LayerKind};
use crate::ops::{self, FilterKind};
use crate::state::{self, CanvasState, Prefs, DOC_EXT};
use crate::tools::{Gesture, SelectMode, Tool};
use solis_color::Rgba8;
use solis_geom::{Point, Rect};
use solis_image::adjust::Adjustments;
use solis_image::selection::Selection;
use solis_image::Surface;
use solis_plugin::registry::PluginRegistry;
use solis_text::{FontDatabase, GlyphCache};
use solis_ui::canvas::CanvasView;
use solis_ui::color_picker::ColorPicker;
use solis_ui::histogram::Histogram;
use solis_ui::project::{self, ProjectHost};
use solis_ui::shell::{AppShell, MenuItem, MenuSpec, ShellAction};
use solis_ui::theme::Theme;
use std::path::PathBuf;

/// Which dialog window is open, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialog {
    None,
    NewDocument,
    ImageSize,
    CanvasSize,
    FilterGallery,
    Adjustment,
    Develop,
    Export,
    Preferences,
    Plugins,
}

pub struct CanvasApp {
    pub(crate) host: ProjectHost<Document>,
    pub(crate) state: CanvasState,
    pub(crate) shell: AppShell,
    pub(crate) prefs: Prefs,
    pub(crate) canvas: CanvasView,
    pub(crate) histogram: Histogram,
    pub(crate) picker: ColorPicker,
    pub(crate) fonts: Option<std::sync::Arc<FontDatabase>>,
    pub(crate) glyphs: GlyphCache,
    pub(crate) registry: Option<PluginRegistry>,
    /// Per-plugin parameter values, indexed by plugin index.
    pub(crate) plugin_params: Vec<Vec<f32>>,

    pub(crate) dialog: Dialog,
    pub(crate) new_w: u32,
    pub(crate) new_h: u32,
    pub(crate) resize_w: u32,
    pub(crate) resize_h: u32,
    pub(crate) filter_kind: FilterKind,
    pub(crate) filter_amount: f32,
    pub(crate) last_filter: Option<(FilterKind, f32)>,
    pub(crate) export_path: String,
    pub(crate) export_format: solis_image::codec::Format,
    pub(crate) export_quality: u8,
    pub(crate) export_scale: f32,
    pub(crate) develop_exposure: f32,
    pub(crate) develop_temp: f32,
    pub(crate) develop_tint: f32,
    pub(crate) develop_path: Option<PathBuf>,
    pub(crate) adjust_target: Adjustments,
    pub(crate) show_limitations: bool,
    pub(crate) initialized: bool,
    pub(crate) last_frame_ms: u64,
    pub(crate) fps_estimate: f32,
    pub(crate) cursor_px: Option<(u32, u32)>,
}

impl CanvasApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_context(&cc.egui_ctx)
    }

    /// Build the application against a bare context.
    ///
    /// `new` only ever used `cc.egui_ctx`, so taking the context directly lets the
    /// same code path be constructed in a headless test without a window or GPU.
    pub fn with_context(ctx: &egui::Context) -> Self {
        let mut host: ProjectHost<Document> = ProjectHost::new(state::APP_NAME, DOC_EXT);
        let prefs = Prefs::from_settings(&host.settings);
        host.autosave_interval_ms = prefs.autosave_minutes as u64 * 60_000;
        let mut shell = AppShell::new(state::APP_NAME, state::APP_VERSION).with_brand("canvas");
        shell.set_help(state::help_entries());
        install_menus(&mut shell);
        Theme::Dark.apply(ctx);

        let mut picker = ColorPicker::default();
        picker.color = Rgba8::BLACK;

        let mut canvas = CanvasView::new();
        canvas.checkerboard = prefs.checkerboard;

        let mut app = Self {
            host,
            state: CanvasState::default(),
            shell,
            prefs,
            canvas,
            histogram: Histogram::default(),
            picker,
            fonts: None,
            glyphs: GlyphCache::new(512),
            registry: None,
            plugin_params: Vec::new(),
            dialog: Dialog::None,
            new_w: 1280,
            new_h: 800,
            resize_w: 1280,
            resize_h: 800,
            filter_kind: FilterKind::GaussianBlur,
            filter_amount: 3.0,
            last_filter: None,
            export_path: String::new(),
            export_format: solis_image::codec::Format::Png,
            export_quality: 92,
            export_scale: 1.0,
            develop_exposure: 0.0,
            develop_temp: 0.0,
            develop_tint: 0.0,
            develop_path: None,
            adjust_target: Adjustments::default(),
            show_limitations: false,
            initialized: false,
            last_frame_ms: 0,
            fps_estimate: 60.0,
            cursor_px: None,
        };
        app.resize_w = app.host.doc.width;
        app.resize_h = app.host.doc.height;
        app
    }

    /// One-time initialisation that needs a live context.
    pub(crate) fn initialize(&mut self, ctx: &egui::Context) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        // System fonts, offline only.
        let db = FontDatabase::load_system();
        self.shell.status = format!("{} font families available", db.len());
        self.fonts = Some(std::sync::Arc::new(db));
        // Plugin registry (pure local folder scan).
        let mut reg = PluginRegistry::new().with_default_root(state::APP_NAME);
        reg.scan();
        self.registry = Some(reg);
        // Offer recovery of an autosave journal if one is pending.
        if let Some(path) = self.host.pending_recovery().last().cloned() {
            if let Ok(doc) = self.host.autosave.load::<Document>(&path) {
                self.host.doc = doc;
                self.host.dirty = true;
                self.state.notify("Recovered autosaved document", true);
            }
            let _ = self.host.autosave.clear(&self.host.session_id);
        }
        self.state.touch();
        self.refresh_histogram(ctx);
    }

    // ----------------------------------------------------------------- state

    /// Record an undo checkpoint before mutating the document.
    pub(crate) fn checkpoint(&mut self, label: &str) {
        let bytes = state::document_bytes(&self.host.doc);
        self.host.checkpoint(label, bytes);
    }

    /// Mark the document dirty and invalidate the composited proof.
    pub(crate) fn touch(&mut self) {
        self.state.touch();
        self.host.dirty = true;
    }

    pub(crate) fn fonts_ref(&self) -> Option<&FontDatabase> {
        self.fonts.as_deref()
    }

    /// Composite the whole document at full resolution.
    pub(crate) fn composite_full(&mut self) -> Surface {
        let fonts = self.fonts.clone();
        self.host
            .doc
            .composite(fonts.as_deref(), &mut self.glyphs, 1.0)
    }

    /// Rebuild the on-screen proof when the revision or the target scale changed.
    pub(crate) fn rebuild_proof(&mut self) {
        let doc_pixels = self.host.doc.width as u64 * self.host.doc.height as u64;
        let scale = if self.state.full_quality
            || self.prefs.preview_pixels == 0
            || doc_pixels <= self.prefs.preview_pixels
        {
            1.0
        } else {
            self.host.doc.render_scale(self.prefs.preview_pixels)
        };
        let needs = match &self.state.proof {
            Some((rev, s, _)) => *rev != self.state.revision || (*s - scale).abs() > 1e-6,
            None => true,
        };
        if !needs {
            return;
        }
        let t0 = state::now_ms();
        let fonts = self.fonts.clone();
        let surf = self
            .host
            .doc
            .composite(fonts.as_deref(), &mut self.glyphs, scale);
        self.state.last_composite_ms = state::now_ms().saturating_sub(t0);
        self.state.proof = Some((self.state.revision, scale, surf));
    }

    pub(crate) fn proof(&self) -> Option<&Surface> {
        self.state.proof.as_ref().map(|(_, _, s)| s)
    }

    pub(crate) fn refresh_histogram(&mut self, ctx: &egui::Context) {
        if let Some(s) = self.proof().cloned() {
            self.histogram.set_surface(&s);
        }
        ctx.request_repaint();
    }

    /// The document rect in document coordinates.
    pub(crate) fn doc_rect(&self) -> Rect {
        Rect::new(
            0.0,
            0.0,
            self.host.doc.width as f32,
            self.host.doc.height as f32,
        )
    }

    pub(crate) fn active_selection(&self) -> Option<Selection> {
        self.host.doc.selection.as_ref().map(|m| Selection {
            width: m.1,
            height: m.2,
            mask: m.0.as_ref().clone(),
        })
    }

    // --------------------------------------------------------------- actions

    /// Dispatch a menu/shortcut action key. Returns true if it was handled.
    pub(crate) fn dispatch(&mut self, key: &str, ctx: &egui::Context) -> bool {
        // Plugin filters: "plugin:<index>"
        if let Some(rest) = key.strip_prefix("plugin:") {
            if let Ok(idx) = rest.parse::<usize>() {
                self.run_plugin(idx);
            }
            return true;
        }
        match key {
            // ---- Layers
            "layer.new" => {
                self.checkpoint("New Layer");
                let id = self.host.doc.alloc_id();
                let surf = Surface::new(self.host.doc.width, self.host.doc.height);
                self.host
                    .doc
                    .add_layer(Layer::raster(id, "Layer", surf), true);
                let n = self.host.doc.layers.len();
                self.host.doc.layers[self.host.doc.active_layer].name = format!("Layer {n}");
                self.after_edit("New layer");
            }
            "layer.duplicate" => {
                self.checkpoint("Duplicate Layer");
                self.host.doc.duplicate_active();
                self.after_edit("Duplicated layer");
            }
            "layer.delete" => {
                self.checkpoint("Delete Layer");
                if self.host.doc.remove_active().is_some() {
                    self.after_edit("Deleted layer");
                } else {
                    self.state.notify("Cannot delete the last layer", false);
                }
            }
            "layer.merge_down" => {
                self.checkpoint("Merge Down");
                if ops::merge_down(&mut self.host.doc) {
                    self.after_edit("Merged down");
                } else {
                    self.state.notify("Nothing to merge into", false);
                }
            }
            "layer.flatten" => {
                self.checkpoint("Flatten Image");
                let fonts = self.fonts.clone();
                if ops::flatten_document(&mut self.host.doc, fonts.as_deref()) {
                    self.after_edit("Flattened image");
                }
            }
            "layer.group" => {
                self.checkpoint("Group Layers");
                if self.host.doc.group_active().is_some() {
                    self.after_edit("Grouped layer");
                }
            }
            "layer.stamp" => {
                self.checkpoint("Stamp Visible");
                let fonts = self.fonts.clone();
                ops::stamp_visible(&mut self.host.doc, fonts.as_deref());
                self.after_edit("Stamped visible layers");
            }
            "layer.up" => {
                let i = self.host.doc.active_layer;
                if i + 1 < self.host.doc.layers.len() {
                    self.checkpoint("Move Layer Up");
                    self.host.doc.move_layer(i, i + 1);
                    self.after_edit("Moved layer up");
                }
            }
            "layer.down" => {
                let i = self.host.doc.active_layer;
                if i > 0 {
                    self.checkpoint("Move Layer Down");
                    self.host.doc.move_layer(i, i - 1);
                    self.after_edit("Moved layer down");
                }
            }
            "layer.fill" => {
                self.checkpoint("New Fill Layer");
                let color = self.state.brush.color;
                ops::add_fill_layer(&mut self.host.doc, "Fill", color);
                self.after_edit("Added fill layer");
            }
            "layer.text" => {
                self.checkpoint("New Text Layer");
                let style = self.state.text_style.clone();
                let pos = self.state.cursor_doc.unwrap_or(Point::new(40.0, 40.0));
                ops::add_text_layer(&mut self.host.doc, "Text", style, pos.x, pos.y);
                self.after_edit("Added text layer");
            }
            "layer.mask.from_selection" => {
                self.checkpoint("Add Layer Mask");
                if ops::add_mask_from_selection(&mut self.host.doc) {
                    self.after_edit("Layer mask added");
                } else {
                    self.state.notify("Make a selection first", false);
                }
            }
            "layer.mask.invert" => {
                self.checkpoint("Invert Mask");
                if ops::invert_mask(&mut self.host.doc) {
                    self.after_edit("Mask inverted");
                }
            }
            "layer.mask.apply" => {
                self.checkpoint("Apply Mask");
                if ops::apply_mask(&mut self.host.doc) {
                    self.after_edit("Mask applied");
                } else {
                    self.state.notify("Active layer has no mask", false);
                }
            }
            "layer.mask.delete" => {
                self.checkpoint("Delete Mask");
                if ops::delete_mask(&mut self.host.doc) {
                    self.after_edit("Mask removed");
                }
            }
            "layer.clip" => {
                self.checkpoint("Clipping Mask");
                let i = self.host.doc.active_layer;
                if let Some(l) = self.host.doc.layers.get_mut(i) {
                    l.clip_to_below = !l.clip_to_below;
                }
                self.after_edit("Clipping toggled");
            }
            // ---- Adjustments (destructive on the active layer, or as a layer)
            "adj.layer.brightness" => self.add_adjustment(
                "Brightness/Contrast",
                Adjustments {
                    brightness: 0.1,
                    contrast: 0.1,
                    ..Default::default()
                },
            ),
            "adj.layer.exposure" => self.add_adjustment(
                "Exposure",
                Adjustments {
                    exposure: 0.5,
                    ..Default::default()
                },
            ),
            "adj.layer.hsl" => self.add_adjustment(
                "Hue/Saturation",
                Adjustments {
                    hue: 15.0,
                    saturation: 0.15,
                    ..Default::default()
                },
            ),
            "adj.layer.vibrance" => self.add_adjustment(
                "Vibrance",
                Adjustments {
                    vibrance: 0.3,
                    ..Default::default()
                },
            ),
            "adj.layer.bw" => self.add_adjustment(
                "Black & White",
                Adjustments {
                    saturation: -1.0,
                    ..Default::default()
                },
            ),
            "adj.layer.warm" => self.add_adjustment(
                "Warm Photo",
                Adjustments {
                    temperature: 0.25,
                    shadows: 0.1,
                    ..Default::default()
                },
            ),
            "adj.edit" => {
                self.adjust_target = match self.host.doc.active().map(|l| &l.kind) {
                    Some(LayerKind::Adjustment(a)) => **a,
                    _ => Adjustments::default(),
                };
                self.dialog = Dialog::Adjustment;
            }
            // ---- Image
            "image.size" => {
                self.resize_w = self.host.doc.width;
                self.resize_h = self.host.doc.height;
                self.dialog = Dialog::ImageSize;
            }
            "image.canvas" => {
                self.resize_w = self.host.doc.width;
                self.resize_h = self.host.doc.height;
                self.dialog = Dialog::CanvasSize;
            }
            "image.rotate.cw" => {
                self.checkpoint("Rotate 90 CW");
                ops::rotate_document(&mut self.host.doc, true);
                self.after_edit("Rotated 90° clockwise");
            }
            "image.rotate.ccw" => {
                self.checkpoint("Rotate 90 CCW");
                ops::rotate_document(&mut self.host.doc, false);
                self.after_edit("Rotated 90° counter-clockwise");
            }
            "image.flip.h" => {
                self.checkpoint("Flip Horizontal");
                ops::flip_document(&mut self.host.doc, true);
                self.after_edit("Flipped horizontally");
            }
            "image.flip.v" => {
                self.checkpoint("Flip Vertical");
                ops::flip_document(&mut self.host.doc, false);
                self.after_edit("Flipped vertically");
            }
            "image.crop.selection" => {
                if let Some(r) = self.host.doc.selection.as_ref().and_then(|m| {
                    Selection {
                        width: m.1,
                        height: m.2,
                        mask: m.0.as_ref().clone(),
                    }
                    .bounds()
                }) {
                    self.checkpoint("Crop to Selection");
                    ops::crop_document(&mut self.host.doc, r);
                    self.after_edit("Cropped to selection");
                } else {
                    self.state.notify("Make a selection first", false);
                }
            }
            "image.trim" => {
                self.checkpoint("Trim Transparent");
                if let Some(r) = self.content_bounds() {
                    ops::crop_document(&mut self.host.doc, r);
                    self.after_edit("Trimmed transparent edges");
                } else {
                    self.state.notify("Nothing to trim", false);
                }
            }
            // ---- Select
            "select.all" => {
                self.host.doc.select_all();
                self.touch();
                self.state.notify("Selected all", true);
            }
            "select.none" => {
                self.host.doc.deselect();
                self.touch();
                self.state.notify("Deselected", true);
            }
            "select.inverse" => {
                if let Some(sel) = self.active_selection() {
                    let mut sel = sel;
                    sel.invert();
                    self.host.doc.set_selection(Some(sel));
                    self.touch();
                    self.state.notify("Selection inverted", true);
                } else {
                    self.state.notify("Make a selection first", false);
                }
            }
            "select.feather" => {
                if let Some(mut sel) = self.active_selection() {
                    let r = self.prefs.feather.max(1);
                    sel.feather(r);
                    self.host.doc.set_selection(Some(sel));
                    self.touch();
                    self.state.notify(format!("Feathered {r} px"), true);
                } else {
                    self.state.notify("Make a selection first", false);
                }
            }
            "select.grow" => {
                if let Some(mut sel) = self.active_selection() {
                    sel.grow(4);
                    self.host.doc.set_selection(Some(sel));
                    self.touch();
                    self.state.notify("Selection grown 4 px", true);
                } else {
                    self.state.notify("Make a selection first", false);
                }
            }
            "select.save.mask" => {
                self.checkpoint("Selection to Mask");
                if ops::add_mask_from_selection(&mut self.host.doc) {
                    self.after_edit("Selection stored as mask");
                }
            }
            // ---- Filters
            "filter.gallery" => {
                self.filter_amount = self.filter_kind.default_amount();
                self.dialog = Dialog::FilterGallery;
            }
            "filter.repeat" => {
                if let Some((kind, amount)) = self.last_filter {
                    self.apply_filter(kind, amount);
                } else {
                    self.state.notify("No filter to repeat", false);
                }
            }
            "filter.blur.gaussian" => self.apply_filter(FilterKind::GaussianBlur, 4.0),
            "filter.blur.box" => self.apply_filter(FilterKind::BoxBlur, 5.0),
            "filter.blur.motion" => self.apply_filter(FilterKind::BoxBlur, 9.0),
            "filter.sharpen" => self.apply_filter(FilterKind::Sharpen, 1.2),
            "filter.unsharp" => self.apply_filter(FilterKind::UnsharpMask, 1.0),
            "filter.emboss" => self.apply_filter(FilterKind::Emboss, 1.0),
            "filter.edges" => self.apply_filter(FilterKind::FindEdges, 1.0),
            "filter.noise" => self.apply_filter(FilterKind::AddNoise, 10.0),
            "filter.pixelate" => self.apply_filter(FilterKind::Pixelate, 8.0),
            "filter.posterize" => self.apply_filter(FilterKind::Posterize, 5.0),
            "filter.threshold" => self.apply_filter(FilterKind::Threshold, 128.0),
            "filter.median" => self.apply_filter(FilterKind::Median, 1.0),
            "filter.invert" => self.apply_filter(FilterKind::Invert, 1.0),
            "filter.grayscale" => self.apply_filter(FilterKind::Grayscale, 1.0),
            "filter.sepia" => self.apply_filter(FilterKind::Sepia, 1.0),
            "filter.vignette" => self.apply_filter(FilterKind::Vignette, 45.0),
            // ---- File extras
            "file.import.layers" => self.import_as_layer(),
            "file.import.raw" => self.import_raw(),
            "file.export.psd" => self.export_psd(),
            "file.export.dialog" => {
                self.export_path = default_export_name(&self.host);
                self.export_quality = self.prefs.export_quality;
                self.export_scale = 1.0;
                self.dialog = Dialog::Export;
            }
            "file.preferences" => self.dialog = Dialog::Preferences,
            "file.plugins" => {
                if let Some(reg) = &mut self.registry {
                    reg.scan();
                }
                self.dialog = Dialog::Plugins;
            }
            "file.crop.tool" => {
                self.state.tool = Tool::Crop;
                self.dialog = Dialog::None;
            }
            "help.limitations" => self.show_limitations = true,
            "view.fit" => {
                self.state.fit_pending = true;
            }
            "view.100" => {
                self.canvas.zoom = 1.0;
                self.canvas.pan = egui::Vec2::ZERO;
            }
            "view.toggle.checker" => {
                self.prefs.checkerboard = !self.prefs.checkerboard;
                self.canvas.checkerboard = self.prefs.checkerboard;
            }
            "view.full.quality" => {
                self.state.full_quality = !self.state.full_quality;
                self.state.touch();
            }
            _ => return false,
        }
        let _ = ctx;
        true
    }

    /// Common post-edit bookkeeping.
    pub(crate) fn after_edit(&mut self, msg: &str) {
        self.touch();
        self.state.notify(msg, true);
    }

    pub(crate) fn add_adjustment(&mut self, name: &str, adj: Adjustments) {
        self.checkpoint(name);
        ops::add_adjustment_layer(&mut self.host.doc, name, adj);
        self.after_edit(&format!("Added {name} adjustment layer"));
    }

    pub(crate) fn apply_filter(&mut self, kind: FilterKind, amount: f32) {
        self.checkpoint(kind.name());
        let ok = ops::filter_active(&mut self.host.doc, |s| kind.apply(s, amount));
        if ok {
            self.last_filter = Some((kind, amount));
            self.after_edit(&format!("Applied {}", kind.name()));
            self.dialog = Dialog::None;
        } else {
            self.host.undo();
            self.state
                .notify("Select a pixel or fill layer that is not locked", false);
        }
    }

    pub(crate) fn apply_plugin_filter(&mut self) {
        let Some(reg) = &self.registry else {
            return;
        };
        let _ = reg;
    }

    fn run_plugin(&mut self, idx: usize) {
        let Some(reg) = self.registry.as_ref() else {
            return;
        };
        let Some(installed) = reg.plugins.get(idx) else {
            return;
        };
        let name = installed.manifest.name.clone();
        let dir = installed.dir.clone();
        if !installed.enabled {
            self.state.notify(format!("{name} is disabled"), false);
            return;
        }
        match installed.load() {
            Ok(plugin) => {
                let params = self
                    .plugin_params
                    .get(idx)
                    .filter(|v| v.len() == installed.manifest.params.len())
                    .cloned()
                    .unwrap_or_else(|| {
                        installed
                            .manifest
                            .params
                            .iter()
                            .map(|p| p.default)
                            .collect()
                    });
                self.checkpoint(&format!("Plugin {name}"));
                match ops::plugin_filter_active(&mut self.host.doc, &plugin, &params) {
                    Ok(()) => self.after_edit(&format!("Applied plugin {name}")),
                    Err(e) => {
                        self.host.undo();
                        self.state.notify(format!("Plugin failed: {e}"), false);
                    }
                }
            }
            Err(e) => self
                .state
                .notify(format!("Could not load {name}: {e}"), false),
        }
        let _ = dir;
    }

    /// Bounding box of non-transparent content across visible layers.
    pub(crate) fn content_bounds(&self) -> Option<Rect> {
        let mut min_x = i32::MAX;
        let mut min_y = i32::MAX;
        let mut max_x = i32::MIN;
        let mut max_y = i32::MIN;
        for l in &self.host.doc.layers {
            if !l.visible {
                continue;
            }
            if let LayerKind::Raster(p) = &l.kind {
                let s = p.surface();
                // Walk the raw RGBA buffer instead of calling `Surface::get` per
                // pixel: `get` bounds-checks and rebuilds an `Rgba8` for every
                // pixel, which made this scan hundreds of milliseconds on a
                // full-size document.
                let stride = s.width as usize * 4;
                for y in 0..s.height {
                    let row = y as usize * stride;
                    for x in 0..s.width {
                        if s.data[row + x as usize * 4 + 3] == 0 {
                            continue;
                        }
                        let gx = x as i32 + l.offset[0];
                        let gy = y as i32 + l.offset[1];
                        if gx < min_x {
                            min_x = gx;
                        }
                        if gy < min_y {
                            min_y = gy;
                        }
                        if gx + 1 > max_x {
                            max_x = gx + 1;
                        }
                        if gy + 1 > max_y {
                            max_y = gy + 1;
                        }
                    }
                }
            }
        }
        if min_x >= max_x || min_y >= max_y {
            return None;
        }
        Some(Rect::new(
            min_x as f32,
            min_y as f32,
            (max_x - min_x) as f32,
            (max_y - min_y) as f32,
        ))
    }

    // ------------------------------------------------------------ file work

    pub(crate) fn new_document(&mut self, w: u32, h: u32) {
        self.checkpoint("New Document");
        self.host.doc = Document::new(w, h);
        self.host.path = None;
        self.resize_w = w;
        self.resize_h = h;
        self.state.fit_pending = true;
        self.state.proof = None;
        self.touch();
        self.state.notify(format!("New {w}×{h} document"), true);
    }

    pub(crate) fn open_file(&mut self, path: &PathBuf) {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
        {
            Some(ext) if ext == DOC_EXT || ext == "json" => match self.host.open_from(path) {
                Ok(()) => {
                    self.state.fit_pending = true;
                    self.touch();
                    let name = path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    self.state.notify(format!("Opened {name}"), true);
                }
                Err(e) => self.state.notify(format!("Open failed: {e}"), false),
            },
            Some(ext) if ext == "psd" => match std::fs::read(path).map_err(|e| e.to_string()) {
                Ok(bytes) => match solis_image::psd::read_psd(&bytes) {
                    Ok(doc) => {
                        self.checkpoint("Open PSD");
                        self.load_psd(doc);
                        let name = path
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_default();
                        self.after_edit(&format!("Imported {name}"));
                    }
                    Err(e) => self.state.notify(format!("PSD import failed: {e}"), false),
                },
                Err(e) => self.state.notify(format!("Read failed: {e}"), false),
            },
            Some(ext) if solis_image::raw::is_raw_extension(&ext) => {
                self.develop_path = Some(path.clone());
                self.develop_exposure = 0.0;
                self.develop_temp = 0.0;
                self.develop_tint = 0.0;
                self.dialog = Dialog::Develop;
            }
            _ => match solis_image::codec::load(path) {
                Ok(surf) => {
                    self.checkpoint("Open Image");
                    let id = self.host.doc.alloc_id();
                    let mut layer = Layer::raster(id, "Imported", surf.clone());
                    let w = surf.width.max(self.host.doc.width);
                    let h = surf.height.max(self.host.doc.height);
                    self.host.doc = Document::new(w, h);
                    self.host.doc.layers.clear();
                    layer.name = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| "Imported".into());
                    self.host.doc.layers.push(layer);
                    self.host.doc.active_layer = 0;
                    self.resize_w = w;
                    self.resize_h = h;
                    self.state.fit_pending = true;
                    let name = path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    self.after_edit(&format!("Opened {name}"));
                }
                Err(e) => self.state.notify(format!("Unsupported file: {e}"), false),
            },
        }
    }

    fn load_psd(&mut self, psd: solis_image::psd::PsdDocument) {
        self.host.doc = Document::new(psd.width, psd.height);
        self.host.doc.layers.clear();
        for l in &psd.layers {
            let id = self.host.doc.alloc_id();
            let mut layer = Layer::raster(id, &l.name, l.surface.clone());
            layer.offset = [l.left, l.top];
            layer.opacity = l.opacity;
            layer.blend = l.blend_mode;
            layer.visible = l.visible;
            self.host.doc.layers.push(layer);
        }
        if self.host.doc.layers.is_empty() {
            let id = self.host.doc.alloc_id();
            let flat = psd
                .composite
                .clone()
                .unwrap_or_else(|| Surface::new(psd.width, psd.height));
            self.host
                .doc
                .layers
                .push(Layer::raster(id, "Flattened", flat));
        }
        self.host.doc.active_layer = self.host.doc.layers.len() - 1;
        self.resize_w = psd.width;
        self.resize_h = psd.height;
        self.state.fit_pending = true;
    }

    fn import_as_layer(&mut self) {
        let Some(path) = project::pick_open(
            "Import image as layer",
            &[(
                "Images",
                &[
                    "png", "jpg", "jpeg", "tif", "tiff", "webp", "gif", "bmp", "tga", "qoi", "exr",
                    "hdr", "ppm",
                ],
            )],
        ) else {
            return;
        };
        match solis_image::codec::load(&path) {
            Ok(surf) => {
                self.checkpoint("Import Layer");
                let id = self.host.doc.alloc_id();
                let name = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Image".into());
                let layer = Layer::raster(id, &name, surf);
                self.host.doc.add_layer(layer, true);
                self.after_edit(&format!("Imported {name}"));
            }
            Err(e) => self.state.notify(format!("Import failed: {e}"), false),
        }
    }

    fn import_raw(&mut self) {
        let Some(path) = project::pick_open(
            "Open camera RAW",
            &[(
                "RAW",
                &[
                    "dng", "cr2", "nef", "arw", "raf", "orf", "rw2", "pef", "srw",
                ],
            )],
        ) else {
            return;
        };
        self.develop_path = Some(path);
        self.develop_exposure = 0.0;
        self.develop_temp = 0.0;
        self.develop_tint = 0.0;
        self.dialog = Dialog::Develop;
    }

    pub(crate) fn export_psd(&mut self) {
        let Some(path) = project::pick_save(
            "Export layered PSD",
            "document.psd",
            &[("Photoshop", &["psd"])],
        ) else {
            return;
        };
        let fonts = self.fonts.clone();
        let layers = crate::doc::to_psd_layers(&self.host.doc, fonts.as_deref(), &mut self.glyphs);
        let composite = self.composite_full();
        match solis_image::psd::write_psd(
            self.host.doc.width,
            self.host.doc.height,
            &layers,
            &composite,
        ) {
            Ok(bytes) => match std::fs::write(&path, &bytes) {
                Ok(()) => self.state.notify(
                    format!(
                        "Wrote {} ({} layers, {} KB)",
                        path.display(),
                        layers.len(),
                        bytes.len() / 1024
                    ),
                    true,
                ),
                Err(e) => self.state.notify(format!("Write failed: {e}"), false),
            },
            Err(e) => self.state.notify(format!("PSD export failed: {e}"), false),
        }
    }

    /// Run the export described by the export dialog.
    pub(crate) fn run_export(
        &mut self,
        path: PathBuf,
        _format: solis_image::codec::Format,
        quality: u8,
        scale: f32,
    ) {
        self.state.full_quality = true;
        let mut surf = self.composite_full();
        self.state.full_quality = false;
        if (scale - 1.0).abs() > 1e-3 {
            let w = ((surf.width as f32 * scale).round() as u32).max(1);
            let h = ((surf.height as f32 * scale).round() as u32).max(1);
            surf = solis_image::ops::resize(&surf, w, h, solis_image::ops::Resample::Bicubic);
        }
        match solis_image::codec::save(&surf, &path, quality) {
            Ok(()) => {
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                self.state.notify(
                    format!("Exported {} ({} KB)", path.display(), size / 1024),
                    true,
                );
                self.dialog = Dialog::None;
            }
            Err(e) => self.state.notify(format!("Export failed: {e}"), false),
        }
    }

    pub(crate) fn save(&mut self) {
        let path = match self.host.path.clone() {
            Some(p) => p,
            None => {
                let Some(p) = project::pick_save(
                    "Save project",
                    &format!("Untitled.{DOC_EXT}"),
                    &[("Solis Canvas", &[DOC_EXT])],
                ) else {
                    return;
                };
                p
            }
        };
        match self.host.save_to(&path) {
            Ok(()) => self.state.notify(format!("Saved {}", path.display()), true),
            Err(e) => self.state.notify(format!("Save failed: {e}"), false),
        }
    }

    pub(crate) fn save_as(&mut self) {
        let Some(p) = project::pick_save(
            "Save project as",
            &format!("Untitled.{DOC_EXT}"),
            &[("Solis Canvas", &[DOC_EXT])],
        ) else {
            return;
        };
        match self.host.save_to(&p) {
            Ok(()) => self.state.notify(format!("Saved {}", p.display()), true),
            Err(e) => self.state.notify(format!("Save failed: {e}"), false),
        }
    }

    pub(crate) fn open_dialog(&mut self) {
        if let Some(p) = project::pick_open(
            "Open document",
            &[
                ("Solis Canvas", &[DOC_EXT]),
                (
                    "Images",
                    &[
                        "png", "jpg", "jpeg", "tif", "tiff", "webp", "psd", "exr", "hdr",
                    ],
                ),
                ("RAW", &["dng", "cr2", "nef", "arw", "raf"]),
                ("All", &["*"]),
            ],
        ) {
            self.open_file(&p);
        }
    }

    // ---------------------------------------------------------- tool input

    /// Handle single-key tool shortcuts. Ignores keys while a text field has focus.
    pub(crate) fn global_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut new_tool: Option<Tool> = None;
        let mut undo = false;
        let mut redo = false;
        let mut zoom_fit = false;
        let mut zoom_100 = false;
        let mut brush_bigger = false;
        let mut brush_smaller = false;
        let mut deselect = false;
        let mut select_all = false;
        let mut invert = false;
        ctx.input_mut(|i| {
            let shift = i.modifiers.shift;
            let cmd = i.modifiers.command;
            if !cmd {
                use egui::Key::*;
                if i.consume_key(egui::Modifiers::NONE, V) {
                    new_tool = Some(Tool::Move);
                }
                if i.consume_key(egui::Modifiers::NONE, B) {
                    new_tool = Some(Tool::Brush);
                }
                if i.consume_key(egui::Modifiers::NONE, E) {
                    new_tool = Some(Tool::Eraser);
                }
                if i.consume_key(egui::Modifiers::NONE, S) {
                    new_tool = Some(Tool::Clone);
                }
                if i.consume_key(egui::Modifiers::NONE, J) {
                    new_tool = Some(Tool::Healing);
                }
                if i.consume_key(egui::Modifiers::NONE, G) {
                    new_tool = Some(Tool::Gradient);
                }
                if i.consume_key(egui::Modifiers::NONE, K) {
                    new_tool = Some(Tool::Fill);
                }
                if i.consume_key(egui::Modifiers::NONE, I) {
                    new_tool = Some(Tool::Picker);
                }
                if i.consume_key(egui::Modifiers::NONE, T) {
                    new_tool = Some(Tool::Text);
                }
                if i.consume_key(egui::Modifiers::NONE, P) {
                    new_tool = Some(Tool::Pen);
                }
                if i.consume_key(egui::Modifiers::NONE, H) {
                    new_tool = Some(Tool::Hand);
                }
                if i.consume_key(egui::Modifiers::NONE, C) {
                    new_tool = Some(Tool::Crop);
                }
                if i.consume_key(egui::Modifiers::NONE, W) {
                    new_tool = Some(Tool::MagicWand);
                }
                if i.consume_key(egui::Modifiers::NONE, M) {
                    new_tool = Some(if shift {
                        Tool::EllipseSelect
                    } else {
                        Tool::RectSelect
                    });
                }
                if i.consume_key(egui::Modifiers::NONE, L) {
                    new_tool = Some(if shift { Tool::PolySelect } else { Tool::Lasso });
                }
                if i.consume_key(egui::Modifiers::NONE, U) {
                    new_tool = Some(if shift {
                        Tool::ShapeEllipse
                    } else {
                        Tool::ShapeRect
                    });
                }
                let mods_shift = egui::Modifiers::SHIFT;
                if i.consume_key(mods_shift, OpenBracket) {
                    brush_smaller = true;
                }
                if i.consume_key(mods_shift, CloseBracket) {
                    brush_bigger = true;
                } else if i.consume_key(egui::Modifiers::NONE, OpenBracket) {
                    brush_smaller = true;
                } else if i.consume_key(egui::Modifiers::NONE, CloseBracket) {
                    brush_bigger = true;
                }
                if i.consume_key(egui::Modifiers::NONE, X) {
                    std::mem::swap(&mut self.state.brush.color, &mut self.state.brush.secondary);
                }
                if i.consume_key(egui::Modifiers::NONE, Escape) {
                    self.state.gesture = Gesture::None;
                    self.state.poly_points.clear();
                }
                if i.consume_key(egui::Modifiers::NONE, Enter) {
                    self.close_polygon();
                }
                if i.consume_key(egui::Modifiers::NONE, Delete)
                    || i.consume_key(egui::Modifiers::NONE, Backspace)
                {
                    self.checkpoint("Clear");
                    if ops::clear_selection(&mut self.host.doc) {
                        self.after_edit("Cleared selection");
                    }
                }
            }
            if cmd {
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
                    zoom_fit = true;
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num1) {
                    zoom_100 = true;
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
                if i.consume_key(
                    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                    egui::Key::I,
                ) {
                    invert = true;
                }
            }
        });
        if let Some(t) = new_tool {
            self.set_tool(t);
        }
        if brush_bigger {
            self.state.brush.brush.size = (self.state.brush.brush.size + 4.0).min(600.0);
        }
        if brush_smaller {
            self.state.brush.brush.size = (self.state.brush.brush.size - 4.0).max(1.0);
        }
        if undo && self.host.undo() {
            self.state.touch();
            self.state.notify("Undo", true);
        }
        if redo && self.host.redo() {
            self.state.touch();
            self.state.notify("Redo", true);
        }
        if zoom_fit {
            self.state.fit_pending = true;
        }
        if zoom_100 {
            self.canvas.zoom = 1.0;
            self.canvas.pan = egui::Vec2::ZERO;
        }
        if select_all {
            self.host.doc.select_all();
            self.touch();
        }
        if deselect {
            self.host.doc.deselect();
            self.touch();
        }
        if invert {
            let _ = self.dispatch("select.inverse", ctx);
        }
    }

    pub(crate) fn set_tool(&mut self, t: Tool) {
        if self.state.tool != t {
            self.state.gesture = Gesture::None;
            self.state.poly_points.clear();
            if t == Tool::Eraser {
                self.state.brush.brush.mode = solis_image::brush::BrushMode::Erase;
            } else if matches!(t, Tool::Brush | Tool::Clone | Tool::Healing) {
                self.state.brush.brush.mode = solis_image::brush::BrushMode::Paint;
            }
            self.state.tool = t;
        }
    }

    pub(crate) fn close_polygon(&mut self) {
        if self.state.tool == Tool::PolySelect && self.state.poly_points.len() >= 3 {
            let pts = self.state.poly_points.clone();
            let mut path = solis_geom::Path::new();
            let mut sp = solis_geom::SubPath::start(pts[0]);
            for p in &pts[1..] {
                sp.line_to(*p);
            }
            sp.close();
            path.subpaths.push(sp);
            let mut sel = Selection::polygon(self.host.doc.width, self.host.doc.height, &path);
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
            self.host.doc.set_selection(Some(sel));
            self.state.poly_points.clear();
            self.state.gesture = Gesture::None;
            self.touch();
            self.state.notify("Selection created", true);
        }
    }

    /// Apply the in-progress gesture when the pointer is released.
    pub(crate) fn commit_gesture(&mut self) {
        let gesture = std::mem::replace(&mut self.state.gesture, Gesture::None);
        let tool = self.state.tool;
        match (&gesture, tool) {
            (Gesture::Rect { .. } | Gesture::Ellipse { .. } | Gesture::Lasso { .. }, _) => {
                let existing = self.active_selection();
                if let Some(mut sel) = crate::tools::gesture_selection(
                    &gesture,
                    tool,
                    self.state.select_mode,
                    existing.as_ref(),
                    self.host.doc.width,
                    self.host.doc.height,
                ) {
                    if self.prefs.feather > 0 {
                        sel.feather(self.prefs.feather);
                    }
                    self.host.doc.set_selection(Some(sel));
                    self.touch();
                    self.state.notify("Selection updated", true);
                }
            }
            (Gesture::Crop { start, current }, Tool::Crop) => {
                let r = crate::tools::drag_rect(
                    *start,
                    *current,
                    self.host.doc.width,
                    self.host.doc.height,
                );
                if r.w > 2.0 && r.h > 2.0 {
                    self.checkpoint("Crop");
                    ops::crop_document(&mut self.host.doc, r);
                    self.after_edit("Cropped");
                    self.state.tool = Tool::Move;
                }
            }
            (Gesture::Gradient { start, current }, Tool::Gradient) => {
                let stops = self.state.gradient.stops.clone();
                let mut stops = stops;
                if self.state.gradient.reverse {
                    stops.reverse();
                    stops = stops.into_iter().map(|(t, c)| (1.0 - t, c)).collect();
                    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                }
                self.checkpoint("Gradient");
                if ops::gradient_fill(
                    &mut self.host.doc,
                    *start,
                    *current,
                    &stops,
                    self.state.gradient.radial,
                ) {
                    self.after_edit("Gradient applied");
                }
            }
            (Gesture::Shape { start, current }, tool) => {
                let r = Rect::from_points(*start, *current);
                if r.w >= 1.0 && r.h >= 1.0 {
                    self.checkpoint("Draw Shape");
                    let path = match tool {
                        Tool::ShapeEllipse => {
                            solis_geom::Path::ellipse(r.center(), r.w / 2.0, r.h / 2.0)
                        }
                        _ => solis_geom::Path::rect(r),
                    };
                    let fill = if self.state.shape_fill {
                        Some(self.state.brush.color)
                    } else {
                        None
                    };
                    let stroke = if self.state.shape_stroke {
                        Some(self.state.brush.secondary)
                    } else {
                        None
                    };
                    ops::add_shape_layer(
                        &mut self.host.doc,
                        match tool {
                            Tool::ShapeEllipse => "Ellipse",
                            _ => "Rectangle",
                        },
                        path,
                        fill,
                        stroke,
                        self.state.shape_stroke_width,
                    );
                    self.after_edit("Shape added");
                    self.state.tool = Tool::Move;
                }
            }
            (Gesture::Text { start }, Tool::Text) => {
                self.checkpoint("Add Text");
                let style = self.state.text_style.clone();
                ops::add_text_layer(&mut self.host.doc, "Text", style, start.x, start.y);
                self.after_edit("Text layer added");
            }
            _ => {}
        }
    }

    /// Everything that must happen once per frame before panels are drawn.
    pub(crate) fn begin_frame(&mut self, ctx: &egui::Context) {
        self.initialize(ctx);
        let now = state::now_ms();
        if self.last_frame_ms > 0 {
            let dt = (now - self.last_frame_ms) as f32;
            if dt > 0.0 && dt < 1000.0 {
                self.fps_estimate = self.fps_estimate * 0.9 + (1000.0 / dt) * 0.1;
            }
        }
        self.last_frame_ms = now;
        // Autosave journal.
        self.host.maybe_autosave();
        // Dropped files.
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(p) = dropped {
            self.open_file(&p);
        }
        // Repaint only while something is happening: an active gesture, a job
        // running, or a notice that has to expire. An idle editor should cost
        // nothing, so there is no unconditional 60 Hz loop here.
        let busy = !matches!(self.state.gesture, crate::tools::Gesture::None)
            || self.state.fit_pending
            || self.state.notice_visible().is_some()
            || self.state.job.is_some();
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    pub(crate) fn finish_frame(&mut self, ctx: &egui::Context) {
        // Poll the background job, if any.
        let mut done: Option<(String, Result<String, String>)> = None;
        if let Some((label, job)) = &self.state.job {
            if let Some(res) = job.poll() {
                done = Some((label.clone(), res));
            }
        }
        if let Some((label, res)) = done {
            self.state.job = None;
            match res {
                Ok(msg) => self.state.notify(format!("{label}: {msg}"), true),
                Err(e) => self.state.notify(format!("{label} failed: {e}"), false),
            }
        }
        if let Some((_, job)) = &self.state.job {
            self.shell.progress = Some(job.fraction());
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        } else {
            self.shell.progress = None;
        }
    }
}

/// Install the app-specific menu bar entries.
pub(crate) fn install_menus(shell: &mut AppShell) {
    let custom =
        |label: &'static str, key: &str| MenuItem::new(label, ShellAction::Custom(key.to_string()));

    shell.add_menu(MenuSpec {
        title: "Layer",
        items: vec![
            custom("New Layer", "layer.new").with_shortcut("Ctrl+Shift+N"),
            custom("Duplicate Layer", "layer.duplicate"),
            custom("Delete Layer", "layer.delete"),
            custom("Merge Down", "layer.merge_down").separator(),
            custom("Flatten Image", "layer.flatten"),
            custom("Stamp Visible", "layer.stamp").separator(),
            custom("Group Layers", "layer.group"),
            custom("Move Layer Up", "layer.up"),
            custom("Move Layer Down", "layer.down").separator(),
            custom("New Fill Layer", "layer.fill"),
            custom("New Text Layer", "layer.text"),
            custom(
                "New Adjustment Layer: Brightness/Contrast",
                "adj.layer.brightness",
            ),
            custom("New Adjustment Layer: Exposure", "adj.layer.exposure"),
            custom("New Adjustment Layer: Hue/Saturation", "adj.layer.hsl"),
            custom("New Adjustment Layer: Vibrance", "adj.layer.vibrance"),
            custom("New Adjustment Layer: Black & White", "adj.layer.bw"),
            custom("New Adjustment Layer: Warm Photo", "adj.layer.warm"),
            custom("Edit Adjustment Layer…", "adj.edit").separator(),
            custom("Layer Mask from Selection", "layer.mask.from_selection"),
            custom("Invert Layer Mask", "layer.mask.invert"),
            custom("Apply Layer Mask", "layer.mask.apply"),
            custom("Delete Layer Mask", "layer.mask.delete").separator(),
            custom("Create Clipping Mask", "layer.clip"),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Image",
        items: vec![
            custom("Image Size…", "image.size"),
            custom("Canvas Size…", "image.canvas"),
            custom("Crop to Selection", "image.crop.selection"),
            custom("Trim Transparent Edges", "image.trim").separator(),
            custom("Rotate 90° Clockwise", "image.rotate.cw"),
            custom("Rotate 90° Counter-clockwise", "image.rotate.ccw"),
            custom("Flip Horizontal", "image.flip.h"),
            custom("Flip Vertical", "image.flip.v"),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Select",
        items: vec![
            custom("All", "select.all").with_shortcut("Ctrl+A"),
            custom("Deselect", "select.none").with_shortcut("Ctrl+Shift+A"),
            custom("Inverse", "select.inverse").with_shortcut("Ctrl+Shift+I"),
            custom("Feather…", "select.feather"),
            custom("Grow", "select.grow").separator(),
            custom("Save Selection as Mask", "select.save.mask"),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Filter",
        items: vec![
            custom("Filter Gallery…", "filter.gallery"),
            custom("Repeat Last Filter", "filter.repeat").separator(),
            custom("Gaussian Blur", "filter.blur.gaussian"),
            custom("Box Blur", "filter.blur.box"),
            custom("Motion Blur", "filter.blur.motion"),
            custom("Sharpen", "filter.sharpen"),
            custom("Unsharp Mask", "filter.unsharp"),
            custom("Emboss", "filter.emboss"),
            custom("Find Edges", "filter.edges"),
            custom("Add Noise", "filter.noise"),
            custom("Pixelate", "filter.pixelate"),
            custom("Posterize", "filter.posterize"),
            custom("Threshold", "filter.threshold"),
            custom("Median", "filter.median").separator(),
            custom("Invert", "filter.invert"),
            custom("Black & White", "filter.grayscale"),
            custom("Sepia", "filter.sepia"),
            custom("Vignette", "filter.vignette"),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Extras",
        items: vec![
            custom("Import Image as Layer…", "file.import.layers"),
            custom("Open Camera RAW…", "file.import.raw"),
            custom("Export Layered PSD…", "file.export.psd"),
            custom("Export Image…", "file.export.dialog"),
            custom("Plugin Manager…", "file.plugins").separator(),
            custom("Preferences…", "file.preferences"),
            custom("Known Limitations", "help.limitations"),
        ],
    });
}

/// Default file name for the export dialog.
pub fn default_export_name(host: &ProjectHost<Document>) -> String {
    let stem = host
        .path
        .as_ref()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| "Untitled".to_string());
    format!("{stem}.png")
}

impl eframe::App for CanvasApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame_ui(ui);
    }
}

impl CanvasApp {
    /// One full frame of the application.
    ///
    /// This is the body of `eframe::App::ui` without the `Frame`, so a headless
    /// test can drive the real panels, menus and canvas through
    /// `egui::Context::run_ui`. `eframe`'s `Frame` is not constructible outside
    /// `eframe`, which is the only reason this is a separate method.
    pub fn frame_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.begin_frame(&ctx);

        // Shell menus + shortcuts
        let mut action: Option<ShellAction> = self.shell.poll_shortcuts(&ctx);
        egui::Panel::top("canvas-menubar").show(ui, |ui| {
            if let Some(a) = self.shell.menu_bar(ui) {
                action = Some(a);
            }
        });
        self.global_keys(&ctx);
        if let Some(a) = action {
            self.handle_shell(a, &ctx);
        }

        // Bottom status bar first so panels know the remaining height.
        egui::Panel::bottom("canvas-status").show(ui, |ui| {
            self.status_bar(ui);
        });
        egui::Panel::top("canvas-options").show(ui, |ui| {
            self.options_bar(ui);
        });
        egui::Panel::left("canvas-tools")
            .resizable(true)
            .default_size(232.0)
            .show(ui, |ui| {
                self.left_panel(ui);
            });
        egui::Panel::right("canvas-layers")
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

impl CanvasApp {
    fn handle_shell(&mut self, action: ShellAction, ctx: &egui::Context) {
        if self.shell.handle_common(&action, ctx) {
            return;
        }
        match action {
            ShellAction::New => {
                self.new_w = 1280;
                self.new_h = 800;
                self.dialog = Dialog::NewDocument;
            }
            ShellAction::Open => self.open_dialog(),
            ShellAction::Save => self.save(),
            ShellAction::SaveAs => self.save_as(),
            ShellAction::Import => self.import_as_layer(),
            ShellAction::Export => {
                self.export_path = default_export_name(&self.host);
                self.dialog = Dialog::Export;
            }
            ShellAction::Undo => {
                if self.host.undo() {
                    self.state.touch();
                }
            }
            ShellAction::Redo => {
                if self.host.redo() {
                    self.state.touch();
                }
            }
            ShellAction::SelectAll => {
                let _ = self.dispatch("select.all", ctx);
            }
            ShellAction::Deselect => {
                let _ = self.dispatch("select.none", ctx);
            }
            ShellAction::Delete => {
                if ops::clear_selection(&mut self.host.doc) {
                    self.after_edit("Cleared");
                }
            }
            ShellAction::ZoomIn => self.canvas.zoom = (self.canvas.zoom * 1.25).min(64.0),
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
}
