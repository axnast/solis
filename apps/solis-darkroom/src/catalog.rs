//! The photo catalog: persistent records, ratings, flags, keywords, develop blobs.
//!
//! The catalog is a single JSON document stored in the app config directory. It is
//! small on purpose: it holds *metadata only*, never pixels. Every record points at
//! an absolute file path on disk.

use crate::develop::DevelopSettings;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Colour label attached to a photo (Lightroom's six swatches).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorLabel {
    #[default]
    None,
    Red,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl ColorLabel {
    pub const ALL: [ColorLabel; 6] = [
        ColorLabel::None,
        ColorLabel::Red,
        ColorLabel::Yellow,
        ColorLabel::Green,
        ColorLabel::Blue,
        ColorLabel::Purple,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            ColorLabel::None => "None",
            ColorLabel::Red => "Red",
            ColorLabel::Yellow => "Yellow",
            ColorLabel::Green => "Green",
            ColorLabel::Blue => "Blue",
            ColorLabel::Purple => "Purple",
        }
    }

    /// RGB swatch used by the UI.
    pub fn rgb(&self) -> (u8, u8, u8) {
        match self {
            ColorLabel::None => (120, 124, 132),
            ColorLabel::Red => (226, 86, 86),
            ColorLabel::Yellow => (230, 196, 70),
            ColorLabel::Green => (98, 200, 126),
            ColorLabel::Blue => (86, 148, 232),
            ColorLabel::Purple => (168, 112, 226),
        }
    }

    /// Next label in the cycle (used by the keyboard shortcut).
    pub fn next(&self) -> ColorLabel {
        match self {
            ColorLabel::None => ColorLabel::Red,
            ColorLabel::Red => ColorLabel::Yellow,
            ColorLabel::Yellow => ColorLabel::Green,
            ColorLabel::Green => ColorLabel::Blue,
            ColorLabel::Blue => ColorLabel::Purple,
            ColorLabel::Purple => ColorLabel::None,
        }
    }
}

/// Pick / reject flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Flag {
    #[default]
    None,
    Pick,
    Reject,
}

impl Flag {
    pub fn name(&self) -> &'static str {
        match self {
            Flag::None => "Unflagged",
            Flag::Pick => "Pick",
            Flag::Reject => "Reject",
        }
    }
}

/// Capture metadata pulled from EXIF at import time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureMeta {
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<u32>,
    pub exposure_time: Option<String>,
    pub f_number: Option<String>,
    pub focal_length: Option<String>,
    pub date_time: Option<String>,
    pub width: u32,
    pub height: u32,
    /// True when the file was decoded through the RAW path.
    pub is_raw: bool,
}

impl CaptureMeta {
    /// One-line summary for the metadata panel.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(c) = &self.camera {
            parts.push(c.clone());
        }
        if let Some(l) = &self.lens {
            parts.push(l.clone());
        }
        if let Some(iso) = self.iso {
            parts.push(format!("ISO {iso}"));
        }
        if let Some(e) = &self.exposure_time {
            parts.push(e.clone());
        }
        if let Some(f) = &self.f_number {
            parts.push(f.clone());
        }
        if let Some(f) = &self.focal_length {
            parts.push(f.clone());
        }
        if parts.is_empty() {
            "No capture metadata".to_string()
        } else {
            parts.join("  ·  ")
        }
    }
}

/// One photo in the catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Photo {
    pub id: u64,
    /// Absolute path to the original file. Never rewritten by the app.
    pub path: PathBuf,
    /// Display name (file stem plus extension).
    pub name: String,
    pub meta: CaptureMeta,
    /// 0..5 stars, always clamped on set.
    pub rating: u8,
    pub label: ColorLabel,
    pub flag: Flag,
    pub keywords: Vec<String>,
    pub develop: DevelopSettings,
    /// True when this record is a virtual copy of another photo.
    pub virtual_copy: bool,
    /// For virtual copies, the id of the master record.
    pub master_id: Option<u64>,
    /// Import order, used for stable default sorting.
    pub imported_seq: u64,
    /// Cached file size in bytes at import time (0 when unknown).
    pub file_bytes: u64,
    /// Set when the file could not be found at the last scan.
    pub missing: bool,
}

impl Default for Photo {
    fn default() -> Self {
        Self {
            id: 0,
            path: PathBuf::new(),
            name: String::new(),
            meta: CaptureMeta::default(),
            rating: 0,
            label: ColorLabel::None,
            flag: Flag::None,
            keywords: Vec::new(),
            develop: DevelopSettings::default(),
            virtual_copy: false,
            master_id: None,
            imported_seq: 0,
            file_bytes: 0,
            missing: false,
        }
    }
}

impl Photo {
    /// Clamp and set the star rating.
    pub fn set_rating(&mut self, stars: i32) {
        self.rating = stars.clamp(0, 5) as u8;
    }

    pub fn add_keyword(&mut self, kw: &str) -> bool {
        let kw = kw.trim();
        if kw.is_empty() {
            return false;
        }
        if self.keywords.iter().any(|k| k.eq_ignore_ascii_case(kw)) {
            return false;
        }
        self.keywords.push(kw.to_string());
        self.keywords.sort();
        true
    }

    pub fn remove_keyword(&mut self, kw: &str) -> bool {
        let before = self.keywords.len();
        self.keywords.retain(|k| !k.eq_ignore_ascii_case(kw));
        self.keywords.len() != before
    }

    pub fn has_keyword(&self, kw: &str) -> bool {
        self.keywords.iter().any(|k| k.eq_ignore_ascii_case(kw))
    }

    /// True if every filename component matches the (case-insensitive) query.
    pub fn matches_text(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        if self.name.to_lowercase().contains(&q) {
            return true;
        }
        if self.keywords.iter().any(|k| k.to_lowercase().contains(&q)) {
            return true;
        }
        if let Some(c) = &self.meta.camera {
            if c.to_lowercase().contains(&q) {
                return true;
            }
        }
        self.path.to_string_lossy().to_lowercase().contains(&q)
    }
}

/// Library filter state. All criteria must match (logical AND).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    pub text: String,
    pub min_rating: u8,
    pub labels: Vec<ColorLabel>,
    pub flag: Option<Flag>,
    /// `None` = any; `Some(true)` = only virtual copies.
    pub virtual_copies: Option<bool>,
    /// `None` = any; `Some(true)` = only RAWs.
    pub raw_only: Option<bool>,
    pub keywords: Vec<String>,
    pub missing_only: bool,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
            && self.min_rating == 0
            && self.labels.is_empty()
            && self.flag.is_none()
            && self.virtual_copies.is_none()
            && self.raw_only.is_none()
            && self.keywords.is_empty()
            && !self.missing_only
    }

    pub fn matches(&self, p: &Photo) -> bool {
        if self.missing_only && !p.missing {
            return false;
        }
        if p.rating < self.min_rating {
            return false;
        }
        if !self.labels.is_empty() && !self.labels.contains(&p.label) {
            return false;
        }
        if let Some(f) = self.flag {
            if p.flag != f {
                return false;
            }
        }
        if let Some(vc) = self.virtual_copies {
            if p.virtual_copy != vc {
                return false;
            }
        }
        if let Some(raw) = self.raw_only {
            if p.meta.is_raw != raw {
                return false;
            }
        }
        if !self.keywords.iter().all(|k| p.has_keyword(k)) {
            return false;
        }
        p.matches_text(&self.text)
    }
}

/// Library sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SortOrder {
    #[default]
    ImportOrder,
    Name,
    Rating,
    CaptureDate,
}

impl SortOrder {
    pub fn name(&self) -> &'static str {
        match self {
            SortOrder::ImportOrder => "Import order",
            SortOrder::Name => "File name",
            SortOrder::Rating => "Rating",
            SortOrder::CaptureDate => "Capture date",
        }
    }
}

/// A user preset stored on disk alongside the catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserPreset {
    pub name: String,
    pub settings: DevelopSettings,
}

/// The whole catalog document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub schema: u32,
    pub next_id: u64,
    pub photos: Vec<Photo>,
    /// Resolved from disk at load time; not serialised as part of the record set.
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            schema: 1,
            next_id: 1,
            photos: Vec::new(),
            path: None,
        }
    }
}

/// Outcome of importing a batch of candidate files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub added: usize,
    pub duplicates: usize,
    pub failed: usize,
    pub new_ids: Vec<u64>,
    pub errors: Vec<String>,
}

impl Catalog {
    // ---------------------------------------------------------------- queries

    pub fn get(&self, id: u64) -> Option<&Photo> {
        self.photos.iter().find(|p| p.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Photo> {
        self.photos.iter_mut().find(|p| p.id == id)
    }

    pub fn len(&self) -> usize {
        self.photos.len()
    }

    pub fn is_empty(&self) -> bool {
        self.photos.is_empty()
    }

    /// All keywords present in the catalog, sorted and deduplicated.
    pub fn all_keywords(&self) -> Vec<String> {
        let mut set: BTreeSet<String> = BTreeSet::new();
        for p in &self.photos {
            for k in &p.keywords {
                set.insert(k.clone());
            }
        }
        set.into_iter().collect()
    }

    /// Photo ids matching `filter`, in `order`.
    pub fn query(&self, filter: &Filter, order: SortOrder) -> Vec<u64> {
        let mut hits: Vec<&Photo> = self.photos.iter().filter(|p| filter.matches(p)).collect();
        match order {
            SortOrder::ImportOrder => hits.sort_by_key(|p| p.imported_seq),
            SortOrder::Name => hits.sort_by_key(|a| a.name.to_lowercase()),
            SortOrder::Rating => hits.sort_by(|a, b| {
                b.rating
                    .cmp(&a.rating)
                    .then(a.imported_seq.cmp(&b.imported_seq))
            }),
            SortOrder::CaptureDate => hits.sort_by(|a, b| {
                a.meta
                    .date_time
                    .cmp(&b.meta.date_time)
                    .then(a.imported_seq.cmp(&b.imported_seq))
            }),
        }
        hits.into_iter().map(|p| p.id).collect()
    }

    // ---------------------------------------------------------------- import

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        id
    }

    /// Whether `path` is already catalogued (compared case-insensitively on Windows).
    pub fn contains_path(&self, path: &Path) -> bool {
        let key = path_key(path);
        self.photos.iter().any(|p| path_key(&p.path) == key)
    }

    /// Add one file if it is not already in the catalog.
    ///
    /// `meta` is normally produced by the caller from EXIF; it may be empty when the
    /// file could not be read, in which case the record is still created so the user
    /// can see (and repair) it.
    pub fn import_file(&mut self, path: &Path, meta: CaptureMeta, bytes: u64) -> Option<u64> {
        if self.contains_path(path) {
            return None;
        }
        let id = self.alloc_id();
        let seq = self
            .photos
            .iter()
            .map(|p| p.imported_seq)
            .max()
            .unwrap_or(0)
            + 1;
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let photo = Photo {
            id,
            path: path.to_path_buf(),
            name,
            meta,
            imported_seq: seq,
            file_bytes: bytes,
            ..Default::default()
        };
        self.photos.push(photo);
        Some(id)
    }

    /// Import many paths, deduplicating against the catalog *and* within the batch.
    pub fn import_paths<I, F>(&mut self, paths: I, mut meta_for: F) -> ImportReport
    where
        I: IntoIterator<Item = PathBuf>,
        F: FnMut(&Path) -> Result<CaptureMeta, String>,
    {
        let mut report = ImportReport::default();
        let mut seen: BTreeSet<String> = self.photos.iter().map(|p| path_key(&p.path)).collect();
        for path in paths {
            let key = path_key(&path);
            if seen.contains(&key) {
                report.duplicates += 1;
                continue;
            }
            match meta_for(&path) {
                Ok(meta) => {
                    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    if let Some(id) = self.import_file(&path, meta, bytes) {
                        seen.insert(key);
                        report.added += 1;
                        report.new_ids.push(id);
                    } else {
                        report.duplicates += 1;
                    }
                }
                Err(e) => {
                    report.failed += 1;
                    if report.errors.len() < 20 {
                        report.errors.push(format!("{}: {e}", path.display()));
                    }
                }
            }
        }
        report
    }

    // ------------------------------------------------------------- set ops

    pub fn set_rating(&mut self, id: u64, stars: i32) {
        if let Some(p) = self.get_mut(id) {
            p.set_rating(stars);
        }
    }

    pub fn set_rating_many(&mut self, ids: &[u64], stars: i32) {
        for &id in ids {
            self.set_rating(id, stars);
        }
    }

    pub fn set_flag_many(&mut self, ids: &[u64], flag: Flag) {
        for &id in ids {
            if let Some(p) = self.get_mut(id) {
                p.flag = flag;
            }
        }
    }

    pub fn set_label_many(&mut self, ids: &[u64], label: ColorLabel) {
        for &id in ids {
            if let Some(p) = self.get_mut(id) {
                p.label = label;
            }
        }
    }

    /// Copy develop settings from one photo to others (Lightroom "Sync settings").
    pub fn sync_develop(&mut self, source: u64, targets: &[u64]) -> usize {
        let Some(src) = self.get(source).map(|p| p.develop.clone()) else {
            return 0;
        };
        let mut n = 0;
        for &id in targets {
            if id == source {
                continue;
            }
            if let Some(p) = self.get_mut(id) {
                p.develop = src.clone();
                n += 1;
            }
        }
        n
    }

    /// Create a virtual copy: same file, independent edit stack.
    pub fn create_virtual_copy(&mut self, id: u64) -> Option<u64> {
        let mut copy = self.get(id)?.clone();
        let new_id = self.alloc_id();
        copy.id = new_id;
        copy.virtual_copy = true;
        copy.master_id = Some(id);
        copy.imported_seq = self
            .photos
            .iter()
            .map(|p| p.imported_seq)
            .max()
            .unwrap_or(0)
            + 1;
        self.photos.push(copy);
        Some(new_id)
    }

    /// Remove records by id (never deletes files). Returns how many were removed.
    pub fn remove_many(&mut self, ids: &[u64]) -> usize {
        let before = self.photos.len();
        self.photos.retain(|p| !ids.contains(&p.id));
        // Virtual copies whose master is gone become masters themselves.
        let masters: Vec<u64> = self.photos.iter().map(|p| p.id).collect();
        for p in &mut self.photos {
            if let Some(m) = p.master_id {
                if !masters.contains(&m) {
                    p.master_id = None;
                }
            }
        }
        before - self.photos.len()
    }

    /// Rescan the filesystem and mark records whose file has disappeared.
    /// Returns the number of newly-missing records.
    pub fn refresh_missing(&mut self) -> usize {
        let mut newly = 0;
        for p in &mut self.photos {
            let missing = !p.path.exists();
            if missing && !p.missing {
                newly += 1;
            }
            p.missing = missing;
        }
        newly
    }

    /// Find photos whose develop settings differ from `theirs` (bulk-select helper).
    pub fn developers_equal(&self, a: u64, b: u64) -> bool {
        match (self.get(a), self.get(b)) {
            (Some(x), Some(y)) => x.develop == y.develop,
            _ => false,
        }
    }

    // ------------------------------------------------------------ persistence

    /// Serialise to pretty JSON.
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| e.to_string())
    }

    /// Parse from JSON. Missing fields fall back to defaults thanks to `serde(default)`.
    pub fn from_json(s: &str) -> Result<Catalog, String> {
        serde_json::from_str(s).map_err(|e| e.to_string())
    }

    /// Write the catalog atomically to `path`.
    pub fn save_to(&mut self, path: &Path) -> Result<(), String> {
        let data = self.to_json()?;
        solis_core::error::write_file_atomic(path, data.as_bytes()).map_err(|e| e.to_string())?;
        self.path = Some(path.to_path_buf());
        Ok(())
    }

    /// Load a catalog, returning an empty one if the file does not exist.
    pub fn load_from(path: &Path) -> Result<Catalog, String> {
        if !path.exists() {
            let mut c = Catalog::default();
            c.path = Some(path.to_path_buf());
            return Ok(c);
        }
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut c = Self::from_json(&String::from_utf8_lossy(&bytes))?;
        c.path = Some(path.to_path_buf());
        Ok(c)
    }
}

/// Normalise a path for dedupe comparison (case-insensitive on Windows/macOS).
pub fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        s.to_lowercase()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(id: u64, name: &str) -> Photo {
        Photo {
            id,
            name: name.into(),
            path: PathBuf::from(format!("C:/shots/{name}")),
            ..Default::default()
        }
    }

    #[test]
    fn rating_is_clamped() {
        let mut p = photo(1, "a.jpg");
        p.set_rating(9);
        assert_eq!(p.rating, 5);
        p.set_rating(-4);
        assert_eq!(p.rating, 0);
        p.set_rating(3);
        assert_eq!(p.rating, 3);
    }

    #[test]
    fn import_dedupes_paths_and_batch_duplicates() {
        let mut c = Catalog::default();
        let files = vec![
            PathBuf::from("C:/shots/one.jpg"),
            PathBuf::from("C:/shots/two.jpg"),
            PathBuf::from("C:/shots/one.jpg"), // duplicate inside the batch
        ];
        let report = c.import_paths(files, |_| Ok(CaptureMeta::default()));
        assert_eq!(report.added, 2);
        assert_eq!(report.duplicates, 1);
        assert_eq!(c.len(), 2);
        assert_eq!(report.new_ids.len(), 2);
        // Importing again adds nothing.
        let again = c.import_paths(vec![PathBuf::from("C:/shots/one.jpg")], |_| {
            Ok(CaptureMeta::default())
        });
        assert_eq!(again.added, 0);
        assert_eq!(again.duplicates, 1);
    }

    #[test]
    fn import_failure_is_reported_not_fatal() {
        let mut c = Catalog::default();
        let files = vec![
            PathBuf::from("C:/shots/bad.jpg"),
            PathBuf::from("C:/shots/good.jpg"),
        ];
        let r = c.import_paths(files, |p| {
            if p.to_string_lossy().contains("bad") {
                Err("unreadable".into())
            } else {
                Ok(CaptureMeta::default())
            }
        });
        assert_eq!(r.failed, 1);
        assert_eq!(r.added, 1);
        assert_eq!(c.len(), 1);
        assert_eq!(r.errors.len(), 1);
    }

    #[test]
    fn import_creates_unique_increasing_ids() {
        let mut c = Catalog::default();
        let ids: Vec<u64> = (0..5)
            .filter_map(|i| {
                c.import_file(
                    &PathBuf::from(format!("C:/x/{i}.jpg")),
                    CaptureMeta::default(),
                    10,
                )
            })
            .collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 5]);
        assert_eq!(c.next_id, 6);
    }

    #[test]
    fn filters_combine_and_match() {
        let mut c = Catalog::default();
        let a = c
            .import_file(&PathBuf::from("C:/x/a.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        let b = c
            .import_file(&PathBuf::from("C:/x/b.png"), CaptureMeta::default(), 0)
            .unwrap();
        let cc = c
            .import_file(
                &PathBuf::from("C:/x/c.dng"),
                CaptureMeta {
                    is_raw: true,
                    ..Default::default()
                },
                0,
            )
            .unwrap();
        c.set_rating(a, 5);
        c.set_rating(b, 2);
        c.get_mut(cc).unwrap().label = ColorLabel::Blue;
        c.get_mut(a).unwrap().flag = Flag::Pick;

        let picked = c.query(
            &Filter {
                flag: Some(Flag::Pick),
                ..Default::default()
            },
            SortOrder::ImportOrder,
        );
        assert_eq!(picked, vec![a]);

        let starred = c.query(
            &Filter {
                min_rating: 3,
                ..Default::default()
            },
            SortOrder::ImportOrder,
        );
        assert_eq!(starred, vec![a]);

        let labels = c.query(
            &Filter {
                labels: vec![ColorLabel::Blue],
                ..Default::default()
            },
            SortOrder::ImportOrder,
        );
        assert_eq!(labels, vec![cc]);

        let raws = c.query(
            &Filter {
                raw_only: Some(true),
                ..Default::default()
            },
            SortOrder::ImportOrder,
        );
        assert_eq!(raws, vec![cc]);

        let by_text = c.query(
            &Filter {
                text: "b.PNG".into(),
                ..Default::default()
            },
            SortOrder::ImportOrder,
        );
        assert_eq!(by_text, vec![b]);

        assert_eq!(c.query(&Filter::default(), SortOrder::ImportOrder).len(), 3);
        assert!(Filter::default().is_empty());
    }

    #[test]
    fn sort_orders_differ() {
        let mut c = Catalog::default();
        let a = c
            .import_file(&PathBuf::from("C:/x/zebra.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        let b = c
            .import_file(&PathBuf::from("C:/x/alpha.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        c.set_rating(b, 5);
        let f = Filter::default();
        assert_eq!(c.query(&f, SortOrder::ImportOrder), vec![a, b]);
        assert_eq!(c.query(&f, SortOrder::Name), vec![b, a]);
        assert_eq!(c.query(&f, SortOrder::Rating), vec![b, a]);
    }

    #[test]
    fn keywords_are_unique_case_insensitive_and_sorted() {
        let mut p = photo(1, "k.jpg");
        assert!(p.add_keyword("Landscape"));
        assert!(!p.add_keyword("landscape"));
        assert!(p.add_keyword("Autumn"));
        assert!(!p.add_keyword("   "));
        assert_eq!(
            p.keywords,
            vec!["Autumn".to_string(), "Landscape".to_string()]
        );
        assert!(p.has_keyword("LANDSCAPE"));
        assert!(p.remove_keyword("landscape"));
        assert!(!p.has_keyword("Landscape"));
    }

    #[test]
    fn serde_roundtrip_preserves_records() {
        let mut c = Catalog::default();
        let id = c
            .import_file(
                &PathBuf::from("C:/x/r.jpg"),
                CaptureMeta {
                    camera: Some("X-T5".into()),
                    iso: Some(400),
                    ..Default::default()
                },
                1234,
            )
            .unwrap();
        {
            let p = c.get_mut(id).unwrap();
            p.set_rating(4);
            p.label = ColorLabel::Green;
            p.flag = Flag::Pick;
            p.add_keyword("street");
            p.develop.exposure = 0.75;
            p.develop.crop = crate::develop::Crop {
                x: 0.1,
                y: 0.1,
                w: 0.8,
                h: 0.8,
            };
        }
        let json = c.to_json().unwrap();
        let back = Catalog::from_json(&json).unwrap();
        assert_eq!(back.len(), 1);
        let p = back.get(id).unwrap();
        assert_eq!(p.rating, 4);
        assert_eq!(p.label, ColorLabel::Green);
        assert_eq!(p.flag, Flag::Pick);
        assert_eq!(p.keywords, vec!["street".to_string()]);
        assert!((p.develop.exposure - 0.75).abs() < 1e-6);
        assert_eq!(
            p.develop.crop,
            crate::develop::Crop {
                x: 0.1,
                y: 0.1,
                w: 0.8,
                h: 0.8
            }
        );
        assert_eq!(p.meta.iso, Some(400));
        assert_eq!(back.next_id, c.next_id);
    }

    #[test]
    fn persistence_roundtrip_on_disk() {
        let dir = std::env::temp_dir().join(format!("solis-darkroom-cat-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("catalog.json");
        let _ = std::fs::remove_file(&path);

        let mut c = Catalog::load_from(&path).unwrap();
        assert!(c.is_empty(), "missing catalog loads empty");
        c.import_file(&PathBuf::from("C:/x/p.jpg"), CaptureMeta::default(), 99)
            .unwrap();
        c.save_to(&path).unwrap();
        assert!(path.exists());

        let reloaded = Catalog::load_from(&path).unwrap();
        assert_eq!(reloaded.len(), 1);
        assert_eq!(reloaded.photos[0].file_bytes, 99);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_files_are_marked_not_removed() {
        let mut c = Catalog::default();
        let id = c
            .import_file(
                &PathBuf::from("C:/definitely/not/here.jpg"),
                CaptureMeta::default(),
                0,
            )
            .unwrap();
        let added = c.refresh_missing();
        assert_eq!(added, 1);
        assert!(c.get(id).unwrap().missing);
        assert!(c
            .get(id)
            .unwrap()
            .path
            .to_string_lossy()
            .ends_with("here.jpg"));
        // Second scan does not double-count.
        assert_eq!(c.refresh_missing(), 0);
    }

    #[test]
    fn virtual_copy_shares_path_but_not_settings() {
        let mut c = Catalog::default();
        let id = c
            .import_file(&PathBuf::from("C:/x/master.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        c.get_mut(id).unwrap().develop.saturation = 40.0;
        let copy = c.create_virtual_copy(id).unwrap();
        assert_ne!(copy, id);
        assert_eq!(c.get(copy).unwrap().path, c.get(id).unwrap().path);
        assert!(c.get(copy).unwrap().virtual_copy);
        assert_eq!(c.get(copy).unwrap().master_id, Some(id));
        c.get_mut(copy).unwrap().develop.saturation = -50.0;
        assert_eq!(c.get(id).unwrap().develop.saturation, 40.0);
        let vcs = c.query(
            &Filter {
                virtual_copies: Some(true),
                ..Default::default()
            },
            SortOrder::ImportOrder,
        );
        assert_eq!(vcs, vec![copy]);
    }

    #[test]
    fn sync_develop_copies_settings_to_targets() {
        let mut c = Catalog::default();
        let a = c
            .import_file(&PathBuf::from("C:/x/a.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        let b = c
            .import_file(&PathBuf::from("C:/x/b.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        let d = c
            .import_file(&PathBuf::from("C:/x/d.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        c.get_mut(a).unwrap().develop.exposure = 2.0;
        c.get_mut(a).unwrap().develop.hsl.blue.saturation = 30.0;
        let n = c.sync_develop(a, &[b, d, a]);
        assert_eq!(n, 2);
        assert!(c.developers_equal(a, b));
        assert!(c.developers_equal(a, d));
    }

    #[test]
    fn remove_many_keeps_catalog_consistent() {
        let mut c = Catalog::default();
        let a = c
            .import_file(&PathBuf::from("C:/x/a.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        let copy = c.create_virtual_copy(a).unwrap();
        assert_eq!(c.remove_many(&[a]), 1);
        assert!(c.get(a).is_none());
        // Orphaned virtual copy survives and is promoted to a master.
        let c2 = c.get(copy).unwrap();
        assert_eq!(c2.master_id, None);
        assert!(c2.virtual_copy);
    }

    #[test]
    fn missing_json_fields_fall_back_to_defaults() {
        // Forward/backward compatibility: an old catalog without new fields must load.
        let json = r#"{"schema":1,"next_id":2,"photos":[{"id":1,"path":"C:/x/old.jpg","name":"old.jpg","rating":3}]}"#;
        let c = Catalog::from_json(json).unwrap();
        let p = c.get(1).unwrap();
        assert_eq!(p.rating, 3);
        assert_eq!(p.label, ColorLabel::None);
        assert!(p.develop.is_identity());
        assert!(!p.missing);
    }

    #[test]
    fn all_keywords_dedupes_across_photos() {
        let mut c = Catalog::default();
        let a = c
            .import_file(&PathBuf::from("C:/x/a.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        let b = c
            .import_file(&PathBuf::from("C:/x/b.jpg"), CaptureMeta::default(), 0)
            .unwrap();
        c.get_mut(a).unwrap().add_keyword("red");
        c.get_mut(b).unwrap().add_keyword("red");
        c.get_mut(b).unwrap().add_keyword("blue");
        assert_eq!(
            c.all_keywords(),
            vec!["blue".to_string(), "red".to_string()]
        );
    }

    #[test]
    fn color_label_cycles_through_all() {
        let mut l = ColorLabel::None;
        for _ in 0..6 {
            l = l.next();
        }
        assert_eq!(l, ColorLabel::None);
        assert_eq!(ColorLabel::ALL.len(), 6);
    }
}
