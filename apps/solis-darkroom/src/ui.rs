//! The eframe application: wires the shell, panels, canvas and dialogs to the model
//! state in [`crate::app`].
//!
//! Every heavy operation (proof building, import scanning, export) runs on a worker
//! thread; this module only polls their channels once per frame.

use crate::app::{DarkroomState, Dialog, Module, Preferences, ViewMode};
use crate::canvas_view::CanvasState;
use crate::catalog::Catalog;
use crate::export::{collect_items, ExportSettings, ExportWorker};
use crate::library::{expand_paths, format_bytes, ImportWorker};
use crate::presets::PresetStore;
use crate::preview::{PreviewWorker, ProofKey, ProofKind};
use crate::textures::TextureBank;
use solis_core::settings::{config_dir, load_settings, save_settings};
use solis_ui::shell::{AppShell, MenuItem, MenuSpec, ShellAction};
use solis_ui::theme::Theme;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP_NAME: &str = "Darkroom";
pub const APP_VERSION: &str = "0.1.0";

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct DarkroomApp {
    pub shell: AppShell,
    pub state: DarkroomState,
    pub canvas: CanvasState,
    pub textures: TextureBank,
    pub prefs_path: PathBuf,
    pub catalog_path: PathBuf,
    /// Tone-curve editor scratch state (synced from the current photo on change).
    pub curve: solis_ui::curve_editor::CurveEditor,
    /// Photo id the curve editor was last synced from.
    pub curve_photo: Option<u64>,
    /// Selected HSL band index in the develop panel.
    pub hsl_channel: usize,
    /// Keyword text field in the library inspector.
    pub keyword_input: String,
    import_worker: Option<ImportWorker>,
    show_limitations: bool,
}

impl DarkroomApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_context(&cc.egui_ctx)
    }

    /// Build against a bare context so a headless test can drive the real app.
    pub fn with_context(ctx: &egui::Context) -> Self {
        let cfg = config_dir("Solis Darkroom");
        let _ = std::fs::create_dir_all(&cfg);
        let prefs_path = cfg.join("preferences.json");
        let catalog_path = cfg.join("catalog.json");

        let mut prefs: Preferences = load_settings(&prefs_path);
        prefs = prefs.sanitized();

        let mut shell = AppShell::new(APP_NAME, APP_VERSION).with_brand("darkroom");
        shell.set_help(crate::help::help_entries());
        install_menus(&mut shell);
        Theme::Dark.apply(ctx);

        let mut state = DarkroomState::new(prefs);
        // Restore the last catalog, or an empty one.
        let path = state
            .prefs
            .last_catalog
            .clone()
            .unwrap_or_else(|| catalog_path.clone());
        match Catalog::load_from(&path) {
            Ok(c) => {
                state.status = format!("Loaded catalog with {} photo(s)", c.len());
                state.catalog = c;
            }
            Err(e) => {
                state.notice = Some((format!("Catalog load failed: {e}"), false));
                state.catalog = Catalog::default();
            }
        }
        state.worker = Some(PreviewWorker::spawn());
        state.preset_store = Some(PresetStore::new(PresetStore::default_dir()));
        state.refresh_visible();

        let mut app = Self {
            shell,
            state,
            canvas: CanvasState::new(),
            textures: TextureBank::new(),
            prefs_path,
            catalog_path: path,
            curve: solis_ui::curve_editor::CurveEditor::default(),
            curve_photo: None,
            hsl_channel: 0,
            keyword_input: String::new(),
            import_worker: None,
            show_limitations: false,
        };
        app.pump(ctx);
        app
    }

    // ------------------------------------------------------------- housekeeping

    /// Poll workers, then make sure the proof the UI needs has been requested.
    ///
    /// Background work reports progress through a channel, so the window only
    /// needs to repaint while something is actually in flight. This keeps the
    /// app at 0% CPU when idle instead of burning a frame every 16 ms.
    fn pump(&mut self, ctx: &egui::Context) {
        let mut busy = false;
        if let Some(worker) = self.state.worker.as_mut() {
            let n = worker.poll(&mut self.state.cache);
            if n > 0 {
                self.textures.prune(&self.state.cache);
            }
            busy |= worker.is_busy();
        }
        if self.state.export_worker.is_some() || self.import_worker.is_some() {
            busy = true;
        }
        if let Some(w) = self.state.export_worker.as_mut() {
            if let Some(summary) = w.poll() {
                self.state.status = format!(
                    "Export finished: {} written, {} failed, {} total",
                    summary.succeeded,
                    summary.failed,
                    format_bytes(summary.total_bytes)
                );
                if summary.failed > 0 {
                    let first = summary.errors.first().cloned().unwrap_or_default();
                    self.state.notice = Some((
                        format!("{} export(s) failed — {first}", summary.failed),
                        false,
                    ));
                } else {
                    self.state.notice =
                        Some((format!("Exported {} file(s)", summary.succeeded), true));
                }
                self.state.export_worker = None;
            }
        }
        if let Some(iw) = self.import_worker.as_mut() {
            self.state.import_done = iw.done;
            self.state.import_total = iw.total;
            if let Some(files) = iw.poll() {
                // The worker already read metadata; the catalog side inserts and
                // deduplicates. Unreadable files are still recorded (empty metadata) so
                // the user can see them and subsequently repair or remove them.
                use crate::catalog::path_key;
                use std::collections::HashMap;

                let scan_errors = iw.scan_errors.clone();
                let mut metas: HashMap<String, (crate::catalog::CaptureMeta, bool)> =
                    HashMap::new();
                let mut paths = Vec::with_capacity(files.len());
                let mut unreadable = 0usize;
                let mut scanned_bytes = 0u64;
                for f in files {
                    let readable = f.meta.is_ok();
                    if !readable {
                        unreadable += 1;
                    }
                    scanned_bytes += f.bytes;
                    let meta = f.meta.unwrap_or_default();
                    metas.insert(path_key(&f.path), (meta, readable));
                    paths.push(f.path);
                }
                let report = self.state.catalog.import_paths(paths, |p| {
                    Ok(metas
                        .get(&path_key(p))
                        .map(|(m, _)| m.clone())
                        .unwrap_or_default())
                });
                // Only count unreadable files that actually made it into the catalog.
                let unreadable = report
                    .new_ids
                    .iter()
                    .filter(|id| {
                        self.state
                            .catalog
                            .get(**id)
                            .map(|p| {
                                !metas
                                    .get(&path_key(&p.path))
                                    .map(|(_, r)| *r)
                                    .unwrap_or(true)
                            })
                            .unwrap_or(false)
                    })
                    .count()
                    .min(unreadable);

                self.state.catalog_dirty = true;
                self.state.importing = false;
                self.import_worker = None;
                self.state.refresh_visible();
                self.state.status = format!(
                    "Import: {} added, {} duplicate(s), {unreadable} unreadable, {} path error(s) — scanned {}",
                    report.added,
                    report.duplicates,
                    scan_errors.len(),
                    format_bytes(scanned_bytes)
                );
                if let Some(first) = scan_errors.first() {
                    self.state.notice = Some((format!("Import: {first}"), false));
                } else {
                    self.state.notice = Some((
                        format!("Imported {} photo(s)", report.added),
                        report.added > 0,
                    ));
                }
                self.save_catalog_quiet();
            }
        }
        self.request_current_proof();
        if self.state.catalog_dirty && now_ms().saturating_sub(self.state.last_save_ms) > 15_000 {
            self.save_catalog_quiet();
        }
        if busy {
            // Poll again shortly; a worker is producing results.
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    fn request_current_proof(&mut self) {
        let Some(worker) = self.state.worker.as_ref() else {
            return;
        };
        // Canvas proof (developed).
        if let Some((key, settings)) = self.state.canvas_request(ProofKind::Standard) {
            if !self.state.cache.contains(&key) {
                if let Some(p) = self.state.current_photo() {
                    let path = p.path.clone();
                    worker.request(key, &path, &settings);
                }
            }
        }
        // "Before" proof, only when the view needs it.
        if matches!(self.state.view_mode, ViewMode::Before | ViewMode::Split) {
            if let Some((key, settings)) = self.state.canvas_request(ProofKind::Original) {
                if !self.state.cache.contains(&key) {
                    if let Some(p) = self.state.current_photo() {
                        let path = p.path.clone();
                        worker.request(key, &path, &settings);
                    }
                }
            }
        }
        // Thumbnails for the visible page only, and only when no canvas work is queued.
        let visible: Vec<u64> = self.state.visible.clone();
        let mut budget = if worker.pending_count() > 0 { 0 } else { 24 };
        for id in visible {
            if budget == 0 {
                break;
            }
            if let Some(key) = self.state.thumb_key(id) {
                if !self.state.cache.contains(&key) {
                    if let Some(p) = self.state.catalog.get(id) {
                        let path = p.path.clone();
                        let settings = p.develop.clone();
                        if worker.request(key, &path, &settings) {
                            budget -= 1;
                        }
                    }
                }
            }
        }
    }

    fn save_catalog_quiet(&mut self) {
        let path = self.catalog_path.clone();
        match self.state.catalog.save_to(&path) {
            Ok(()) => {
                self.state.last_save_ms = now_ms();
                self.state.catalog_dirty = false;
            }
            Err(e) => {
                self.state.notice = Some((format!("Catalog save failed: {e}"), false));
            }
        }
    }

    pub(crate) fn save_catalog(&mut self) {
        let path = self.catalog_path.clone();
        match self.state.catalog.save_to(&path) {
            Ok(()) => {
                self.state.catalog_dirty = false;
                self.state.last_save_ms = now_ms();
                self.state.status = format!("Catalog saved to {}", path.display());
                self.state.prefs.last_catalog = Some(path);
                self.save_prefs();
            }
            Err(e) => self.state.notice = Some((format!("Catalog save failed: {e}"), false)),
        }
    }

    pub(crate) fn save_prefs(&mut self) {
        let path = self.prefs_path.clone();
        let _ = save_settings(&path, &self.state.prefs);
    }

    // --------------------------------------------------------------- commands

    /// Import a set of paths (folders are expanded by the worker).
    pub fn import_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if let Some(first) = paths.iter().find(|p| p.is_dir()) {
            self.state.prefs.last_import_dir = Some(first.clone());
        }
        self.state.importing = true;
        self.state.import_done = 0;
        self.state.import_total = 0;
        self.state.status = "Scanning for photos…".into();
        self.import_worker = Some(ImportWorker::spawn(paths));
    }

    fn import_folder_dialog(&mut self) {
        if let Some(dir) = rfd::FileDialog::new()
            .set_title("Import folder")
            .pick_folder()
        {
            self.import_paths(vec![dir]);
        }
    }

    fn import_files_dialog(&mut self) {
        if let Some(files) = rfd::FileDialog::new()
            .set_title("Import photos")
            .add_filter(
                "Images",
                &[
                    "png", "jpg", "jpeg", "tif", "tiff", "dng", "cr2", "nef", "arw", "raf", "orf",
                    "rw2",
                ],
            )
            .pick_files()
        {
            self.import_paths(files);
        }
    }

    fn toggle_crop_mode(&mut self) {
        self.canvas.cropping = !self.canvas.cropping;
        if self.canvas.cropping {
            self.canvas.request_fit();
        }
        let mode = if self.canvas.cropping {
            "Crop mode on"
        } else {
            "Crop mode off"
        };
        self.state.status = mode.into();
    }

    /// Open a catalog file the user picks, replacing the in-memory catalog.
    ///
    /// A failed load leaves the current catalog untouched and reports the error.
    fn open_catalog_dialog(&mut self) {
        let Some(p) = rfd::FileDialog::new()
            .set_title("Open catalog")
            .add_filter("JSON", &["json"])
            .pick_file()
        else {
            return;
        };
        match Catalog::load_from(&p) {
            Ok(c) => {
                let n = c.len();
                let missing = c.photos.iter().filter(|p| p.missing).count();
                self.state.catalog = c;
                self.catalog_path = p.clone();
                self.state.cache.clear();
                self.state.current = None;
                self.state.selection.clear();
                self.state.anchor = None;
                self.state.refresh_visible();
                self.state.prefs.last_catalog = Some(p.clone());
                self.save_prefs();
                self.state.status = format!("Opened {} ({n} photo(s))", p.display());
                if missing > 0 {
                    self.state.notice =
                        Some((format!("{missing} record(s) point at missing files"), false));
                } else {
                    self.state.notice = Some((format!("Opened catalog with {n} photo(s)"), true));
                }
            }
            Err(e) => self.state.notice = Some((format!("Open failed: {e}"), false)),
        }
    }

    /// Start over with an empty catalog saved to a file the user picks.
    ///
    /// Nothing is destroyed implicitly: the previous catalog file is never overwritten
    /// unless the user picks that same path, and cancelling leaves the current catalog
    /// untouched.
    fn new_catalog(&mut self) {
        let Some(p) = rfd::FileDialog::new()
            .set_title("New catalog — choose where to save it")
            .add_filter("JSON", &["json"])
            .set_file_name("catalog.json")
            .save_file()
        else {
            self.state.status = "New catalog cancelled".into();
            return;
        };
        self.catalog_path = p.clone();
        self.state.catalog = Catalog::default();
        self.state.cache.clear();
        self.state.current = None;
        self.state.selection.clear();
        self.state.refresh_visible();
        self.state.catalog_dirty = true;
        match self.state.catalog.save_to(&p) {
            Ok(()) => {
                self.state.catalog_dirty = false;
                self.state.last_save_ms = now_ms();
                self.state.prefs.last_catalog = Some(p.clone());
                self.save_prefs();
                self.state.status = format!("New empty catalog -> {}", p.display());
                self.state.notice = Some(("New empty catalog".into(), true));
            }
            Err(e) => {
                self.state.notice = Some((format!("Could not write {}: {e}", p.display()), false))
            }
        }
    }

    pub(crate) fn start_export(&mut self) {
        let ids = if self.state.export_selection_only {
            let t = self.state.target_ids();
            if t.is_empty() {
                self.state.visible.clone()
            } else {
                t
            }
        } else {
            self.state.visible.clone()
        };
        if ids.is_empty() {
            self.state.notice = Some(("Export: no photos selected".into(), false));
            return;
        }
        let items = collect_items(&self.state.catalog, &ids);
        let mut opts = self.state.prefs.export.clone();
        if opts.output_dir.as_os_str().is_empty() {
            self.state.dialog = Dialog::Export;
            self.state.notice = Some(("Export: choose an output folder first".into(), false));
            return;
        }
        opts = opts.sanitized();
        self.state.status = format!("Exporting {} photo(s)…", items.len());
        self.state.export_worker = Some(ExportWorker::spawn(items, opts));
    }

    fn handle_shell_action(&mut self, action: ShellAction, ctx: &egui::Context) {
        if self.shell.handle_common(&action, ctx) {
            return;
        }
        match action {
            ShellAction::New => self.new_catalog(),
            // "Open…" opens a saved *catalog*; importing photos is Import (Ctrl+I).
            ShellAction::Open => self.open_catalog_dialog(),
            ShellAction::Save => self.save_catalog(),
            ShellAction::SaveAs => {
                if let Some(p) = rfd::FileDialog::new()
                    .set_title("Save catalog as")
                    .add_filter("JSON", &["json"])
                    .set_file_name("catalog.json")
                    .save_file()
                {
                    self.catalog_path = p;
                    self.save_catalog();
                }
            }
            ShellAction::Import => self.import_folder_dialog(),
            ShellAction::Export => {
                self.state.dialog = Dialog::Export;
            }
            ShellAction::Copy => {
                self.state.copy_develop();
            }
            ShellAction::Paste => {
                self.state.paste_develop();
            }
            ShellAction::SelectAll => self.state.select_all_visible(),
            ShellAction::Deselect => {
                if let Some(cur) = self.state.current {
                    self.state.select_only(cur);
                }
            }
            ShellAction::Delete => {
                self.state.remove_selected();
            }
            ShellAction::ZoomIn => {
                self.canvas.zoom = (self.canvas.zoom * 1.25).min(32.0);
            }
            ShellAction::ZoomOut => {
                self.canvas.zoom = (self.canvas.zoom / 1.25).max(0.02);
            }
            ShellAction::ZoomFit => self.canvas.request_fit(),
            ShellAction::Zoom100 => {
                self.canvas.zoom = 1.0;
                self.canvas.pan = egui::Vec2::ZERO;
            }
            ShellAction::Preferences => self.state.dialog = Dialog::Preferences,
            ShellAction::Custom(key) => self.custom_action(&key),
            _ => {}
        }
    }

    fn custom_action(&mut self, key: &str) {
        match key {
            "catalog.save" => self.save_catalog(),
            "catalog.check_missing" => {
                let n = self.state.catalog.refresh_missing();
                self.state.catalog_dirty = true;
                self.state.refresh_visible();
                self.state.notice = Some((format!("{n} photo(s) newly marked missing"), n == 0));
            }
            "catalog.open" => self.open_catalog_dialog(),
            "catalog.new" => self.new_catalog(),
            "photo.virtual_copy" => {
                self.state.create_virtual_copy();
            }
            "photo.copy_settings" => {
                self.state.copy_develop();
            }
            "photo.paste_settings" => {
                self.state.paste_develop();
            }
            "photo.sync_settings" => {
                self.state.sync_to_selection();
            }
            "photo.reset" => {
                self.state.reset_develop();
            }
            "photo.remove" => {
                self.state.remove_selected();
            }
            "view.toggle_module" => {
                self.state.module = match self.state.module {
                    Module::Library => Module::Develop,
                    Module::Develop => Module::Library,
                };
            }
            "view.before_after" => {
                self.state.view_mode = self.state.view_mode.toggle_before_after();
            }
            "view.crop" => self.toggle_crop_mode(),
            "view.histogram" => self.state.show_histogram = !self.state.show_histogram,
            "view.filmstrip" => self.state.prefs.show_filmstrip = !self.state.prefs.show_filmstrip,
            "view.right_panel" => {
                self.state.prefs.show_right_panel = !self.state.prefs.show_right_panel
            }
            "edit.keyword" => {
                // Keywords are added from the metadata panel field; just point at it.
                self.state.prefs.show_right_panel = true;
                self.state.status = "Type a keyword in the Keywords field and press Enter".into();
            }
            "help.limitations" => self.show_limitations = true,
            "export.start" => self.start_export(),
            "import.files" => self.import_files_dialog(),
            "preset.save" => self.state.dialog = Dialog::SavePreset,
            other => {
                self.shell.last_unavailable =
                    Some(format!("Action '{other}' is not available in this build"));
            }
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let mut rating: Option<i32> = None;
        let mut step: Option<isize> = None;
        let mut extend = false;
        let mut label_next = false;
        let mut pick = false;
        let mut reject = false;
        let mut before_after = false;
        let mut crop = false;
        ctx.input(|i| {
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = ev
                {
                    if modifiers.ctrl || modifiers.alt {
                        continue;
                    }
                    match key {
                        egui::Key::Num0 => rating = Some(0),
                        egui::Key::Num1 => rating = Some(1),
                        egui::Key::Num2 => rating = Some(2),
                        egui::Key::Num3 => rating = Some(3),
                        egui::Key::Num4 => rating = Some(4),
                        egui::Key::Num5 => rating = Some(5),
                        egui::Key::P => pick = true,
                        egui::Key::X => reject = true,
                        egui::Key::Backslash => before_after = true,
                        egui::Key::C => crop = true,
                        egui::Key::Num6 => label_next = true,
                        egui::Key::ArrowRight | egui::Key::ArrowDown => {
                            step = Some(1);
                            extend = modifiers.shift;
                        }
                        egui::Key::ArrowLeft | egui::Key::ArrowUp => {
                            step = Some(-1);
                            extend = modifiers.shift;
                        }
                        _ => {}
                    }
                }
            }
        });
        if let Some(stars) = rating {
            self.state.set_rating(stars);
        }
        if pick {
            self.state.toggle_flag();
        }
        if reject {
            self.state.toggle_reject();
        }
        if label_next {
            self.state.cycle_label();
        }
        if before_after {
            self.state.view_mode = self.state.view_mode.toggle_before_after();
        }
        if crop {
            self.toggle_crop_mode();
        }
        if let Some(d) = step {
            if extend {
                self.state.step_extend(d);
            } else {
                self.state.step(d);
            }
        }
    }

    fn handle_drop(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            let (files, _errors) = expand_paths(&dropped);
            if files.is_empty() {
                self.state.notice =
                    Some(("Dropped items contain no supported photos".into(), false));
            } else {
                self.import_paths(dropped);
            }
        }
    }

    pub fn limitations_visible(&self) -> bool {
        self.show_limitations
    }

    pub fn set_limitations_visible(&mut self, v: bool) {
        self.show_limitations = v;
    }
}

fn install_menus(shell: &mut AppShell) {
    let custom =
        |label: &'static str, key: &str| MenuItem::new(label, ShellAction::Custom(key.to_string()));
    shell.add_menu(MenuSpec {
        title: "Catalog",
        items: vec![
            custom("New empty catalog", "catalog.new"),
            custom("Open catalog…", "catalog.open"),
            custom("Save catalog", "catalog.save").with_shortcut("Ctrl+S"),
            custom("Check missing files", "catalog.check_missing").separator(),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Photo",
        items: vec![
            custom("Copy develop settings", "photo.copy_settings").with_shortcut("Ctrl+Shift+C"),
            custom("Paste develop settings", "photo.paste_settings").with_shortcut("Ctrl+Shift+V"),
            custom("Sync settings to selection", "photo.sync_settings"),
            custom("Reset develop settings", "photo.reset").separator(),
            custom("Create virtual copy", "photo.virtual_copy"),
            custom("Remove from catalog", "photo.remove")
                .with_shortcut("Del")
                .separator(),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Darkroom",
        items: vec![
            custom("Library / Develop", "view.toggle_module"),
            custom("Before / After", "view.before_after").with_shortcut("\\"),
            custom("Crop overlay", "view.crop").with_shortcut("C"),
            custom("Show histogram", "view.histogram"),
            custom("Show right panel", "view.right_panel"),
            custom("Show filmstrip", "view.filmstrip").separator(),
            custom("Save as user preset…", "preset.save"),
            custom("Export…", "export.start").with_shortcut("Ctrl+Shift+E"),
        ],
    });
    shell.add_menu(MenuSpec {
        title: "Help",
        items: vec![custom("Known limitations", "help.limitations")],
    });
}

/// The colours used by the app chrome (kept in one place for the panels).
pub struct Chrome;

impl Chrome {
    pub const CANVAS_BG: egui::Color32 = egui::Color32::from_rgb(24, 25, 29);
    pub const STRIPE: egui::Color32 = egui::Color32::from_rgb(36, 40, 47);
    pub const TEXT_WEAK: egui::Color32 = egui::Color32::from_rgb(150, 157, 170);
    pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(76, 160, 255);
    pub const STAR: egui::Color32 = egui::Color32::from_rgb(240, 196, 90);
    pub const DANGER: egui::Color32 = egui::Color32::from_rgb(232, 96, 96);
    pub const OK: egui::Color32 = egui::Color32::from_rgb(96, 200, 140);
}

impl eframe::App for DarkroomApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame_ui(ui);
    }
}

impl DarkroomApp {
    /// One full frame; the body of eframe::App::ui without the Frame.
    pub fn frame_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.pump(&ctx);
        self.handle_drop(&ctx);

        // Menus and global shortcuts.
        let mut action = self.shell.poll_shortcuts(&ctx);
        egui::Panel::top("dr-menubar").show(ui, |ui| {
            if let Some(a) = self.shell.menu_bar(ui) {
                action = Some(a);
            }
        });
        self.keyboard(&ctx);
        if let Some(a) = action {
            self.handle_shell_action(a, &ctx);
        }

        // Status bar first so the panels get the remaining height.
        egui::Panel::bottom("dr-status").show(ui, |ui| {
            self.custom_status_bar(ui);
        });
        egui::Panel::top("dr-toolbar").show(ui, |ui| {
            crate::panels::toolbar(self, ui);
        });
        if self.state.prefs.show_filmstrip {
            egui::Panel::left("dr-filmstrip")
                .resizable(true)
                .default_size(184.0)
                .show(ui, |ui| {
                    crate::panels::filmstrip(self, ui, &ctx);
                });
        }
        if self.state.prefs.show_right_panel {
            egui::Panel::right("dr-develop")
                .resizable(true)
                .default_size(330.0)
                .show(ui, |ui| {
                    crate::panels::right_panel(self, ui, &ctx);
                });
        }
        egui::CentralPanel::default().show(ui, |ui| {
            crate::panels::centre(self, ui, &ctx);
        });

        crate::dialogs::show_all(self, &ctx);
        self.shell.windows(&ctx);
    }

    /// Flush pending work and stop the worker thread when the window closes.
    ///
    /// This is the only place the proof worker is joined: dropping the app without
    /// it would also stop the thread (the `Drop` impl sends `Shutdown`), but joining
    /// here means an in-flight proof is not abandoned mid-write and the catalog is
    /// saved before the process exits.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Drain anything still in flight so no finished proof is thrown away, then
        // persist and stop the worker.
        if let Some(worker) = self.state.worker.as_mut() {
            if worker.poll(&mut self.state.cache) > 0 {
                self.textures.prune(&self.state.cache);
            }
        }
        if self.state.catalog_dirty {
            self.save_catalog_quiet();
        }
        self.save_prefs();
        if let Some(worker) = self.state.worker.as_mut() {
            worker.shutdown();
        }
    }
}

/// Rich status bar: selection counts, proof state, export progress.
impl DarkroomApp {
    fn custom_status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.state.status);
            if let Some((msg, ok)) = &self.state.notice {
                ui.separator();
                ui.label(
                    egui::RichText::new(msg)
                        .color(if *ok { Chrome::OK } else { Chrome::DANGER })
                        .size(11.0),
                );
            }
            ui.separator();
            if let Some(p) = self.state.current_photo() {
                ui.label(format!(
                    "{} · {} star{}",
                    p.name,
                    p.rating,
                    if p.rating == 1 { "" } else { "s" }
                ));

                if p.missing {
                    ui.label(
                        egui::RichText::new("MISSING FILE")
                            .color(Chrome::DANGER)
                            .size(11.0),
                    );
                }
            } else {
                ui.label("No photo selected");
            }
            ui.separator();
            ui.label(format!(
                "{} visible / {} in catalog · {} selected",
                self.state.visible.len(),
                self.state.catalog.len(),
                self.state.selection.len()
            ));
            ui.separator();
            ui.label(format!(
                "cache {} · {} proof(s) · {:.0}% hit",
                format_bytes(self.state.cache.bytes() as u64),
                self.state.cache.len(),
                self.state.cache.hit_rate() * 100.0
            ));
            if let Some(msg) = &self.shell.last_unavailable {
                ui.separator();
                ui.label(egui::RichText::new(msg).color(Chrome::STAR).size(11.0));
            }
            if let Some(w) = self.state.worker.as_ref() {
                let pending = w.pending_count();
                if pending > 0 {
                    ui.separator();
                    ui.label(format!("{pending} proof(s) queued"));
                }
            }
            if let Some(ew) = self.state.export_worker.as_ref() {
                ui.separator();
                ui.label(format!("Exporting {}/{}", ew.done, ew.total));
                ui.add(egui::ProgressBar::new(ew.fraction()).desired_width(140.0));
                if ui.small_button("Cancel").clicked() {
                    ew.cancel();
                }
            }
            if self.state.importing {
                ui.separator();
                ui.label(format!(
                    "Importing {}/{}",
                    self.state.import_done, self.state.import_total
                ));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dirty = if self.state.catalog_dirty { " •" } else { "" };
                ui.label(
                    egui::RichText::new(format!("{}{dirty}", self.state.prefs.sort.name()))
                        .weak()
                        .size(11.0),
                );
                ui.separator();
                let zoom = self.canvas.zoom * 100.0;
                ui.label(
                    egui::RichText::new(format!("{zoom:.0}%"))
                        .monospace()
                        .size(11.0),
                );
                ui.separator();
                ui.label(
                    egui::RichText::new(format!("Solis Darkroom v{APP_VERSION}"))
                        .weak()
                        .size(11.0),
                );
            });
        });
    }

    /// The proof key and settings the canvas/histogram currently wants.
    pub fn canvas_proof_request(&self) -> Option<(ProofKey, crate::develop::DevelopSettings)> {
        let kind = match self.state.view_mode {
            ViewMode::Before => ProofKind::Original,
            _ => ProofKind::Standard,
        };
        self.state.canvas_request(kind)
    }

    /// Pixel dimensions of the current image (original), used by aspect presets and
    /// the crop readout. Falls back to the catalog's recorded capture size.
    pub fn current_image_dims(&self) -> Option<(u32, u32)> {
        let id = self.state.current?;
        if let Some(d) = self.state.cache.original_size_of(id) {
            return Some(d);
        }
        let p = self.state.catalog.get(id)?;
        if p.meta.width > 0 && p.meta.height > 0 {
            Some((p.meta.width, p.meta.height))
        } else {
            None
        }
    }

    /// Launch the export with the given settings (used by the dialog).
    pub fn begin_export(&mut self, opts: ExportSettings) {
        self.state.prefs.export = opts;
        self.save_prefs();
        self.start_export();
    }

    /// The develop state needs a fit when the photo changes.
    pub fn note_photo_change(&mut self) {
        self.canvas.request_fit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_are_registered_on_the_shell() {
        let mut shell = AppShell::new(APP_NAME, APP_VERSION);
        install_menus(&mut shell);
        let titles: Vec<&str> = shell.menus.iter().map(|m| m.title).collect();
        assert!(titles.contains(&"Catalog"));
        assert!(titles.contains(&"Photo"));
        assert!(titles.contains(&"Darkroom"));
        let total_items: usize = shell.menus.iter().map(|m| m.items.len()).sum();
        assert!(
            total_items >= 15,
            "expected a real menu tree, got {total_items} items"
        );
    }

    #[test]
    fn menu_items_point_at_known_commands() {
        let mut shell = AppShell::new("x", "1");
        install_menus(&mut shell);
        let keys: Vec<String> = shell
            .menus
            .iter()
            .flat_map(|m| m.items.iter())
            .filter_map(|i| match &i.action {
                ShellAction::Custom(k) => Some(k.clone()),
                _ => None,
            })
            .collect();
        for required in [
            "catalog.save",
            "catalog.check_missing",
            "photo.copy_settings",
            "photo.paste_settings",
            "photo.sync_settings",
            "photo.virtual_copy",
            "view.before_after",
            "help.limitations",
            "export.start",
        ] {
            assert!(
                keys.iter().any(|k| k == required),
                "menu tree is missing '{required}'"
            );
        }
    }

    #[test]
    fn help_entries_are_attached() {
        let mut shell = AppShell::new(APP_NAME, APP_VERSION);
        shell.set_help(crate::help::help_entries());
        assert!(shell.help_entries.len() > 10);
    }
}
