//! Application state shared by the panels, dialogs and the eframe entry point.
//!
//! This module deliberately contains **no drawing code** so the state transitions
//! (selection, ratings, copy/paste, sync, import) can be unit tested headless.

use crate::catalog::{Catalog, ColorLabel, Filter, Flag, Photo, SortOrder};
use crate::develop::DevelopSettings;
use crate::export::{ExportSettings, ExportWorker};
use crate::presets::PresetStore;
use crate::preview::{PreviewBudget, PreviewWorker, ProofCache, ProofKey, ProofKind};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Which copy of a photo the canvas shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// Developed proof.
    #[default]
    After,
    /// Unedited original.
    Before,
    /// Side-by-side halves (left = before, right = after).
    Split,
}

impl ViewMode {
    pub fn toggle_before_after(self) -> ViewMode {
        match self {
            ViewMode::After => ViewMode::Before,
            _ => ViewMode::After,
        }
    }
}

/// Which left-hand module is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Module {
    #[default]
    Library,
    Develop,
}

/// Modal / floating dialog state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dialog {
    #[default]
    None,
    Export,
    Preferences,
    SavePreset,
}

/// Persistent preferences (JSON in the config dir).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub preview: PreviewBudget,
    pub export: ExportSettings,
    pub show_right_panel: bool,
    pub show_filmstrip: bool,
    pub grid_columns: usize,
    pub sort: SortOrder,
    pub last_import_dir: Option<PathBuf>,
    pub last_catalog: Option<PathBuf>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            preview: PreviewBudget::default(),
            export: ExportSettings::default(),
            show_right_panel: true,
            show_filmstrip: true,
            grid_columns: 4,
            sort: SortOrder::ImportOrder,
            last_import_dir: None,
            last_catalog: None,
        }
    }
}

impl Preferences {
    pub fn sanitized(&self) -> Preferences {
        let mut p = self.clone();
        p.grid_columns = p.grid_columns.clamp(2, 8);
        p.export = p.export.sanitized();
        if p.preview.long_edge < 256 {
            p.preview.long_edge = 1600;
        }
        if p.preview.cache_mb < 16 {
            p.preview.cache_mb = 384;
        }
        p
    }
}

/// The whole model side of the app: catalog + view state + workers.
///
/// Owns no egui types (apart from nothing at all) so it is fully testable.
pub struct DarkroomState {
    pub catalog: Catalog,
    pub prefs: Preferences,
    pub filter: Filter,
    /// Ids currently shown in the filmstrip/grid, in sort order.
    pub visible: Vec<u64>,
    /// The photo shown in the centre canvas.
    pub current: Option<u64>,
    /// Multi-selection (always contains `current` when a photo is selected).
    pub selection: BTreeSet<u64>,
    /// Last photo that had focus, used as the anchor for shift-extend.
    pub anchor: Option<u64>,
    pub view_mode: ViewMode,
    pub module: Module,
    pub dialog: Dialog,
    /// Develop settings copied with "Copy settings".
    pub clipboard: Option<DevelopSettings>,
    pub status: String,
    /// Last error or notice shown in the status bar.
    pub notice: Option<(String, bool)>,
    /// True while a slider is being dragged (avoids re-requesting every frame).
    pub dirty_develop: bool,
    /// Proof cache and worker are created lazily by the UI layer.
    pub cache: ProofCache,
    pub worker: Option<PreviewWorker>,
    pub export_worker: Option<ExportWorker>,
    pub preset_store: Option<PresetStore>,
    pub preset_name: String,
    /// Timestamp of the last time the catalog was written (ms since UNIX epoch).
    pub last_save_ms: u64,
    pub catalog_dirty: bool,
    /// Pending import (paths + progress) — imports run on a thread too.
    pub importing: bool,
    pub import_done: usize,
    pub import_total: usize,
    /// Seed used by the export dialog.
    pub export_selection_only: bool,
    pub show_histogram: bool,
    /// Active crop ratio index into [`crate::develop::CROP_ASPECTS`] (`0` = free).
    pub crop_aspect: usize,
    /// Last photo the crop aspect was applied to (so switching photos resets it to free).
    pub crop_aspect_photo: Option<u64>,
    /// True when the user is in the library grid (left panel) rather than develop.
    pub grid_mode: bool,
}

impl DarkroomState {
    pub fn new(prefs: Preferences) -> Self {
        let prefs = prefs.sanitized();
        let cache = ProofCache::new(prefs.preview.cache_bytes());
        let mut s = Self {
            catalog: Catalog::default(),
            prefs,
            filter: Filter::default(),
            visible: Vec::new(),
            current: None,
            selection: BTreeSet::new(),
            anchor: None,
            view_mode: ViewMode::After,
            module: Module::Library,
            dialog: Dialog::None,
            clipboard: None,
            status: "Ready".into(),
            notice: None,
            dirty_develop: false,
            cache,
            worker: None,
            export_worker: None,
            preset_store: None,
            preset_name: String::new(),
            last_save_ms: 0,
            catalog_dirty: false,
            importing: false,
            import_done: 0,
            import_total: 0,
            export_selection_only: true,
            show_histogram: true,
            crop_aspect: 0,
            crop_aspect_photo: None,
            grid_mode: false,
        };
        s.refresh_visible();
        s
    }

    // ------------------------------------------------------------- selection

    /// Recompute the visible list from the current filter + sort.
    pub fn refresh_visible(&mut self) {
        self.visible = self.catalog.query(&self.filter, self.prefs.sort);
        if let Some(cur) = self.current {
            if !self.visible.contains(&cur) {
                self.current = self.visible.first().copied();
                self.selection.clear();
                if let Some(c) = self.current {
                    self.selection.insert(c);
                    self.anchor = Some(c);
                }
            }
        } else if let Some(&first) = self.visible.first() {
            self.current = Some(first);
            self.selection.insert(first);
            self.anchor = Some(first);
        }
        // Drop selection entries that are no longer visible.
        let visible: BTreeSet<u64> = self.visible.iter().copied().collect();
        self.selection.retain(|id| visible.contains(id));
    }

    pub fn current_photo(&self) -> Option<&Photo> {
        self.current.and_then(|id| self.catalog.get(id))
    }

    pub fn current_settings(&self) -> Option<DevelopSettings> {
        self.current_photo().map(|p| p.develop.clone())
    }

    /// Mutable access to the develop settings of the current photo.
    pub fn current_settings_mut(&mut self) -> Option<&mut DevelopSettings> {
        let id = self.current?;
        self.catalog.get_mut(id).map(|p| &mut p.develop)
    }

    /// Select exactly one photo (clearing the previous selection).
    pub fn select_only(&mut self, id: u64) {
        self.current = Some(id);
        self.selection.clear();
        self.selection.insert(id);
        self.anchor = Some(id);
    }

    /// Toggle a photo in the multi-selection (Ctrl-click).
    pub fn toggle_select(&mut self, id: u64) {
        if self.selection.contains(&id) {
            self.selection.remove(&id);
            if self.current == Some(id) {
                self.current = self.selection.iter().next().copied();
            }
        } else {
            self.selection.insert(id);
            self.current = Some(id);
            self.anchor = Some(id);
        }
    }

    /// Shift-click range select from the anchor to `id`.
    pub fn extend_select(&mut self, id: u64) {
        let anchor = self.anchor.or(self.current).unwrap_or(id);
        let (Some(a), Some(b)) = (
            self.visible.iter().position(|x| *x == anchor),
            self.visible.iter().position(|x| *x == id),
        ) else {
            self.select_only(id);
            return;
        };
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        self.selection.clear();
        for &pid in &self.visible[lo..=hi] {
            self.selection.insert(pid);
        }
        self.current = Some(id);
    }

    pub fn select_all_visible(&mut self) {
        self.selection = self.visible.iter().copied().collect();
        if self.current.is_none() {
            self.current = self.visible.first().copied();
        }
        self.anchor = self.current;
    }

    /// Move the current photo by `delta` positions in the visible list.
    pub fn step(&mut self, delta: isize) -> bool {
        if self.visible.is_empty() {
            return false;
        }
        let pos = self
            .current
            .and_then(|c| self.visible.iter().position(|x| *x == c))
            .unwrap_or(0) as isize;
        let next = (pos + delta).clamp(0, self.visible.len() as isize - 1);
        let id = self.visible[next as usize];
        self.select_only(id);
        true
    }

    /// Step and grow the selection (Shift+arrow).
    ///
    /// The anchor is kept from the first step so repeated presses keep growing the
    /// range instead of collapsing back to a single photo.
    pub fn step_extend(&mut self, delta: isize) -> bool {
        if self.visible.is_empty() {
            return false;
        }
        let anchor = match self.anchor {
            Some(a) if self.visible.contains(&a) => a,
            _ => self.current.unwrap_or(self.visible[0]),
        };
        let pos = self
            .current
            .and_then(|c| self.visible.iter().position(|x| *x == c))
            .unwrap_or(0) as isize;
        let next = (pos + delta).clamp(0, self.visible.len() as isize - 1);
        let id = self.visible[next as usize];
        self.current = Some(id);
        self.anchor = Some(anchor);
        self.extend_select(id);
        true
    }

    /// Ids to act on for batch operations: the selection, or the current photo.
    pub fn target_ids(&self) -> Vec<u64> {
        if self.selection.len() > 1 {
            let mut v: Vec<u64> = self.selection.iter().copied().collect();
            v.sort_by_key(|id| {
                self.visible
                    .iter()
                    .position(|x| x == id)
                    .unwrap_or(usize::MAX)
            });
            v
        } else if let Some(c) = self.current {
            vec![c]
        } else {
            Vec::new()
        }
    }

    // ------------------------------------------------------------- editing

    pub fn set_rating(&mut self, stars: i32) -> usize {
        let ids = self.target_ids();
        self.catalog.set_rating_many(&ids, stars);
        self.catalog_dirty = true;
        self.refresh_visible();
        self.status = format!(
            "Rated {} photo(s) {stars} star{}",
            ids.len(),
            if stars == 1 { "" } else { "s" }
        );

        ids.len()
    }

    pub fn set_flag(&mut self, flag: Flag) -> usize {
        let ids = self.target_ids();
        self.catalog.set_flag_many(&ids, flag);
        self.catalog_dirty = true;
        self.status = format!("Marked {} photo(s) {}", ids.len(), flag.name());
        ids.len()
    }

    pub fn set_label(&mut self, label: ColorLabel) -> usize {
        let ids = self.target_ids();
        self.catalog.set_label_many(&ids, label);
        self.catalog_dirty = true;
        self.status = format!("Labelled {} photo(s) {}", ids.len(), label.name());
        ids.len()
    }

    pub fn cycle_label(&mut self) -> usize {
        let current = self
            .current_photo()
            .map(|p| p.label)
            .unwrap_or(ColorLabel::None);
        self.set_label(current.next())
    }

    pub fn toggle_flag(&mut self) -> usize {
        let current = self.current_photo().map(|p| p.flag).unwrap_or(Flag::None);
        let next = match current {
            Flag::Pick => Flag::None,
            _ => Flag::Pick,
        };
        self.set_flag(next)
    }

    pub fn toggle_reject(&mut self) -> usize {
        let current = self.current_photo().map(|p| p.flag).unwrap_or(Flag::None);
        let next = match current {
            Flag::Reject => Flag::None,
            _ => Flag::Reject,
        };
        self.set_flag(next)
    }

    pub fn add_keyword(&mut self, kw: &str) -> bool {
        let Some(id) = self.current else { return false };
        let ok = match self.catalog.get_mut(id) {
            Some(p) => p.add_keyword(kw),
            None => false,
        };
        if ok {
            self.catalog_dirty = true;
            self.refresh_visible();
        }
        ok
    }

    pub fn remove_keyword(&mut self, kw: &str) -> bool {
        let Some(id) = self.current else { return false };
        let ok = match self.catalog.get_mut(id) {
            Some(p) => p.remove_keyword(kw),
            None => false,
        };
        if ok {
            self.catalog_dirty = true;
            self.refresh_visible();
        }
        ok
    }

    pub fn copy_develop(&mut self) -> bool {
        match self.current_settings() {
            Some(s) => {
                self.clipboard = Some(s);
                self.status = "Copied develop settings".into();
                true
            }
            None => {
                self.notice = Some(("Copy settings: no photo selected".into(), false));
                false
            }
        }
    }

    pub fn paste_develop(&mut self) -> usize {
        let Some(src) = self.clipboard.clone() else {
            self.notice = Some(("Paste settings: clipboard is empty".into(), false));
            return 0;
        };
        let ids = self.target_ids();
        let mut n = 0;
        for id in &ids {
            if let Some(p) = self.catalog.get_mut(*id) {
                p.develop = src.clone();
                n += 1;
            }
        }
        self.catalog_dirty = true;
        self.status = format!("Pasted develop settings into {n} photo(s)");
        n
    }

    /// Lightroom's "Sync settings": copy from the current photo to the selection.
    ///
    /// Photos that already match the source are skipped, so the status message
    /// reports the number of records that actually changed.
    pub fn sync_to_selection(&mut self) -> usize {
        let Some(src) = self.current else { return 0 };
        let targets: Vec<u64> = self
            .target_ids()
            .into_iter()
            .filter(|id| *id != src && !self.catalog.developers_equal(src, *id))
            .collect();
        let n = self.catalog.sync_develop(src, &targets);
        self.catalog_dirty |= n > 0;
        self.status = if n == 0 {
            "Sync: the selection already matches the current photo".to_string()
        } else {
            format!("Synced settings from {src} to {n} photo(s)")
        };
        n
    }

    pub fn reset_develop(&mut self) -> bool {
        match self.current_settings_mut() {
            Some(s) => {
                s.reset();
                self.catalog_dirty = true;
                self.dirty_develop = true;
                self.status = "Reset develop settings".into();
                true
            }
            None => false,
        }
    }

    pub fn create_virtual_copy(&mut self) -> Option<u64> {
        let id = self.current?;
        let copy = self.catalog.create_virtual_copy(id)?;
        self.catalog_dirty = true;
        self.current = Some(copy);
        self.selection.clear();
        self.selection.insert(copy);
        self.anchor = Some(copy);
        self.refresh_visible();
        self.status = "Created virtual copy".into();
        Some(copy)
    }

    pub fn remove_selected(&mut self) -> usize {
        let ids = self.target_ids();
        if ids.is_empty() {
            return 0;
        }
        for &id in &ids {
            self.cache.purge_photo(id);
        }
        let n = self.catalog.remove_many(&ids);
        self.catalog_dirty |= n > 0;
        self.current = None;
        self.selection.clear();
        self.refresh_visible();
        self.status = format!("Removed {n} record(s) from the catalog (files untouched)");
        n
    }

    // ----------------------------------------------------------- proof keys

    /// Proof key for the canvas of the current photo.
    ///
    /// `Standard` keys hash the develop settings of the photo; `Original` keys always
    /// hash the default (un-edited) settings, so the two never collide.
    pub fn canvas_key(&self, kind: ProofKind) -> Option<ProofKey> {
        let p = self.current_photo()?;
        let settings = match kind {
            ProofKind::Original => DevelopSettings::default(),
            _ => p.develop.clone(),
        };
        Some(ProofKey::new(
            p.id,
            &settings,
            kind.max_dim(self.prefs.preview.long_edge),
            kind,
        ))
    }

    /// The proof key *and* the settings blob that must be applied to build it. Used by
    /// the worker so a "before" proof is never built with the develop stack applied.
    pub fn canvas_request(&self, kind: ProofKind) -> Option<(ProofKey, DevelopSettings)> {
        let p = self.current_photo()?;
        let settings = match kind {
            ProofKind::Original => DevelopSettings::default(),
            _ => p.develop.clone(),
        };
        let key = ProofKey::new(
            p.id,
            &settings,
            kind.max_dim(self.prefs.preview.long_edge),
            kind,
        );
        Some((key, settings))
    }

    pub fn thumb_key(&self, id: u64) -> Option<ProofKey> {
        let p = self.catalog.get(id)?;
        Some(ProofKey::new(
            id,
            &p.develop,
            ProofKind::Thumb.max_dim(self.prefs.preview.long_edge),
            ProofKind::Thumb,
        ))
    }

    pub fn sort_by(&mut self, order: SortOrder) {
        self.prefs.sort = order;
        self.refresh_visible();
    }

    /// Update one develop field of the current photo via a closure.
    pub fn edit_develop<F: FnOnce(&mut DevelopSettings)>(&mut self, f: F) {
        if let Some(s) = self.current_settings_mut() {
            f(s);
            self.catalog_dirty = true;
            self.dirty_develop = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CaptureMeta;

    fn state_with(n: usize) -> DarkroomState {
        let mut s = DarkroomState::new(Preferences::default());
        for i in 0..n {
            s.catalog
                .import_file(
                    &PathBuf::from(format!("C:/shots/{i:02}.jpg")),
                    CaptureMeta::default(),
                    0,
                )
                .unwrap();
        }
        s.refresh_visible();
        s
    }

    #[test]
    fn refresh_selects_first_and_prunes_stale_selection() {
        let mut s = state_with(3);
        assert_eq!(s.visible.len(), 3);
        let first = s.visible[0];
        assert_eq!(s.current, Some(first));
        assert!(s.selection.contains(&first));

        s.filter.min_rating = 3;
        s.catalog.set_rating(first, 5);
        s.refresh_visible();
        assert_eq!(s.visible, vec![first]);

        s.filter.min_rating = 0;
        s.refresh_visible();
        assert_eq!(s.visible.len(), 3);
    }

    #[test]
    fn arrow_navigation_and_shift_extend() {
        let mut s = state_with(5);
        let ids = s.visible.clone();
        assert_eq!(s.current, Some(ids[0]));
        assert!(s.step(1));
        assert_eq!(s.current, Some(ids[1]));
        assert_eq!(s.selection.len(), 1);
        // Shift+arrow extends from the anchor (the current photo after a plain step).
        s.step_extend(1);
        assert_eq!(s.current, Some(ids[2]));
        assert_eq!(
            s.selection.len(),
            2,
            "first shift-arrow covers anchor..=current"
        );
        s.step_extend(1);
        assert_eq!(s.current, Some(ids[3]));
        assert_eq!(
            s.selection.len(),
            3,
            "repeated shift-arrows keep growing the range"
        );
        assert!(s.step(-1));
        assert_eq!(s.current, Some(ids[2]));
        // Clamped at the edges.
        s.step(-99);
        assert_eq!(s.current, Some(ids[0]));
        s.step(99);
        assert_eq!(s.current, Some(ids[4]));
    }

    #[test]
    fn toggle_and_extend_selection() {
        let mut s = state_with(4);
        let ids = s.visible.clone();
        s.select_only(ids[0]);
        s.toggle_select(ids[2]);
        assert_eq!(s.selection.len(), 2);
        assert_eq!(s.current, Some(ids[2]));
        s.toggle_select(ids[2]);
        assert_eq!(s.selection.len(), 1);
        s.anchor = Some(ids[0]);
        s.extend_select(ids[3]);
        assert_eq!(s.selection.len(), 4);
        assert_eq!(s.target_ids().len(), 4);
    }

    #[test]
    fn ratings_and_flags_apply_to_the_whole_selection() {
        let mut s = state_with(3);
        s.select_all_visible();
        s.set_rating(4);
        assert!(s
            .visible
            .iter()
            .all(|id| s.catalog.get(*id).unwrap().rating == 4));
        s.set_flag(Flag::Pick);
        assert!(s
            .visible
            .iter()
            .all(|id| s.catalog.get(*id).unwrap().flag == Flag::Pick));
        s.toggle_flag();
        assert_eq!(s.target_ids().len(), 3);
        assert!(s
            .visible
            .iter()
            .all(|id| s.catalog.get(*id).unwrap().flag == Flag::None));
        s.set_label(ColorLabel::Purple);
        assert!(s
            .visible
            .iter()
            .all(|id| s.catalog.get(*id).unwrap().label == ColorLabel::Purple));
        s.cycle_label();
        assert_eq!(s.current_photo().unwrap().label, ColorLabel::None);
    }

    #[test]
    fn copy_paste_and_sync_develop_settings() {
        let mut s = state_with(3);
        let ids = s.visible.clone();
        s.select_only(ids[0]);
        s.edit_develop(|d| {
            d.exposure = 1.2;
            d.hsl.green.saturation = 20.0;
        });
        assert!(s.copy_develop());
        s.select_only(ids[1]);
        assert_eq!(s.paste_develop(), 1);
        assert!((s.catalog.get(ids[1]).unwrap().develop.exposure - 1.2).abs() < 1e-6);
        assert_eq!(
            s.catalog.get(ids[1]).unwrap().develop.hsl.green.saturation,
            20.0
        );

        // Sync: the focused photo is the source, the rest of the selection are targets.
        // Ctrl-click moves focus to the clicked photo, so build the selection first and
        // then edit the focused photo.
        s.select_only(ids[2]);
        s.toggle_select(ids[0]);
        s.toggle_select(ids[1]);
        assert_eq!(s.selection.len(), 3);
        assert_eq!(
            s.current,
            Some(ids[1]),
            "the last toggled photo holds focus"
        );
        s.edit_develop(|d| d.contrast = 33.0);
        let n = s.sync_to_selection();
        assert_eq!(n, 2, "sync must skip the source photo");
        assert_eq!(s.catalog.get(ids[0]).unwrap().develop.contrast, 33.0);
        assert_eq!(s.catalog.get(ids[2]).unwrap().develop.contrast, 33.0);
        assert_eq!(
            s.catalog.get(ids[1]).unwrap().develop.contrast,
            33.0,
            "source keeps its own settings"
        );
    }

    #[test]
    fn paste_without_clipboard_is_a_no_op_with_notice() {
        let mut s = state_with(1);
        assert_eq!(s.paste_develop(), 0);
        assert!(s.notice.is_some());
    }

    #[test]
    fn reset_develop_restores_defaults() {
        let mut s = state_with(1);
        s.edit_develop(|d| d.exposure = 3.0);
        assert!(s.reset_develop());
        assert!(s.current_photo().unwrap().develop.is_identity());
    }

    #[test]
    fn virtual_copy_becomes_current() {
        let mut s = state_with(1);
        let master = s.current.unwrap();
        let copy = s.create_virtual_copy().unwrap();
        assert_ne!(copy, master);
        assert_eq!(s.current, Some(copy));
        assert_eq!(s.current_photo().unwrap().master_id, Some(master));
        assert_eq!(s.visible.len(), 2);
    }

    #[test]
    fn remove_selected_clears_state() {
        let mut s = state_with(2);
        s.select_all_visible();
        assert_eq!(s.remove_selected(), 2);
        assert!(s.catalog.is_empty());
        assert!(s.current.is_none());
        assert!(s.selection.is_empty());
    }

    #[test]
    fn proof_keys_change_with_settings_and_view_mode() {
        let mut s = state_with(1);
        let after = s.canvas_key(ProofKind::Standard).unwrap();
        let original = s.canvas_key(ProofKind::Original).unwrap();
        assert_eq!(original.kind, ProofKind::Original);
        assert_eq!(
            original.settings_hash, after.settings_hash,
            "an unedited photo has the same hash; only the kind differs"
        );
        assert_ne!(original.kind, after.kind);

        s.edit_develop(|d| d.exposure = 2.0);
        let edited = s.canvas_key(ProofKind::Standard).unwrap();
        assert_ne!(
            edited.settings_hash, after.settings_hash,
            "slider move must invalidate the proof"
        );
        assert_eq!(edited.max_dim, s.prefs.preview.long_edge.max(256));
        // The "before" key is independent of the develop stack.
        let original_after_edit = s.canvas_key(ProofKind::Original).unwrap();
        assert_eq!(original_after_edit.settings_hash, original.settings_hash);

        // The request pair carries the settings to apply: empty for Original.
        let (key, settings) = s.canvas_request(ProofKind::Original).unwrap();
        assert_eq!(key.kind, ProofKind::Original);
        assert!(settings.is_identity());
        let (key2, settings2) = s.canvas_request(ProofKind::Standard).unwrap();
        assert_eq!(key2.kind, ProofKind::Standard);
        assert!((settings2.exposure - 2.0).abs() < 1e-6);
    }

    #[test]
    fn thumb_key_is_independent_of_canvas_key() {
        let s = state_with(1);
        let id = s.visible[0];
        let thumb = s.thumb_key(id).unwrap();
        let canvas = s.canvas_key(ProofKind::Standard).unwrap();
        assert_eq!(thumb.kind, ProofKind::Thumb);
        assert!(thumb.max_dim < canvas.max_dim);
    }

    #[test]
    fn view_mode_toggle_is_before_after() {
        assert_eq!(ViewMode::After.toggle_before_after(), ViewMode::Before);
        assert_eq!(ViewMode::Before.toggle_before_after(), ViewMode::After);
        assert_eq!(ViewMode::Split.toggle_before_after(), ViewMode::After);
    }

    #[test]
    fn preferences_are_clamped_on_load() {
        let p = Preferences {
            grid_columns: 99,
            preview: PreviewBudget {
                long_edge: 10,
                cache_mb: 1,
            },
            ..Default::default()
        };
        let p = p.sanitized();
        assert_eq!(p.grid_columns, 8);
        assert_eq!(p.preview.long_edge, 1600);
        assert_eq!(p.preview.cache_mb, 384);
    }

    #[test]
    fn keywords_round_trip_through_state() {
        let mut s = state_with(1);
        assert!(s.add_keyword("travel"));
        assert!(!s.add_keyword("travel"));
        assert!(s.current_photo().unwrap().has_keyword("travel"));
        s.filter.keywords = vec!["travel".into()];
        s.refresh_visible();
        assert_eq!(s.visible.len(), 1);
        s.filter.keywords = vec!["nothing".into()];
        s.refresh_visible();
        assert!(s.visible.is_empty());
        s.filter.keywords.clear();
        s.refresh_visible();
        assert!(s.remove_keyword("TRAVEL"));
        assert!(s.current_photo().unwrap().keywords.is_empty());
    }
}
