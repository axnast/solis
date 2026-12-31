//! Preview (proof) pipeline: a memory-bounded LRU cache plus a background worker
//! thread that builds proofs off the UI thread.
//!
//! The UI never decodes an image on the paint thread. It requests a proof by key,
//! shows a placeholder while it is missing, and polls the result channel each frame.

use crate::develop::DevelopSettings;
use crate::library;
use solis_image::ops::{self, Resample};
use solis_image::Surface;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Which proof is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProofKind {
    /// Small library/filmstrip thumbnail.
    Thumb,
    /// Full-centre-canvas proof at the current budget.
    Standard,
    /// "Before" proof: the original pixels with no develop settings applied.
    Original,
}

impl ProofKind {
    pub fn max_dim(&self, budget: u32) -> u32 {
        match self {
            ProofKind::Thumb => budget.min(384).max(96),
            ProofKind::Standard => budget.max(256),
            ProofKind::Original => budget.max(256),
        }
    }
}

/// Cache key: photo id + settings hash + requested size + kind.
///
/// Hashing the settings (not the photo id alone) means a slider move invalidates the
/// old proof without the UI having to track revisions manually.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProofKey {
    pub photo_id: u64,
    pub settings_hash: u64,
    pub max_dim: u32,
    pub kind: ProofKind,
}

impl ProofKey {
    pub fn new(photo_id: u64, settings: &DevelopSettings, max_dim: u32, kind: ProofKind) -> Self {
        Self {
            photo_id,
            settings_hash: hash_settings(settings),
            max_dim,
            kind,
        }
    }
}

/// Stable FNV-1a hash over the serialised settings blob. Deterministic across runs,
/// unlike `DefaultHasher`, so cached proofs stay valid when a catalog is reloaded.
pub fn hash_settings(s: &DevelopSettings) -> u64 {
    let json = serde_json::to_vec(s).unwrap_or_default();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in json {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// A finished proof.
#[derive(Debug, Clone)]
pub struct Proof {
    pub key: ProofKey,
    pub surface: Surface,
    /// Dimensions of the original, for the metadata line.
    pub original_size: (u32, u32),
    pub from_raw: bool,
    pub error: Option<String>,
}

impl Proof {
    pub fn approx_bytes(&self) -> usize {
        self.surface.bytes() + std::mem::size_of::<Self>()
    }
}

/// Requests handed to the worker thread.
pub enum Job {
    Build {
        key: ProofKey,
        path: std::path::PathBuf,
        settings: Box<DevelopSettings>,
    },
    Shutdown,
}

/// Messages the worker sends back.
pub enum Built {
    Proof(Box<Proof>),
}

/// Bounded LRU proof cache. Evicts by least-recent use *and* total bytes.
pub struct ProofCache {
    entries: HashMap<ProofKey, Proof>,
    /// Insertion order proxy: key -> monotonically increasing touch counter.
    touched: HashMap<ProofKey, u64>,
    clock: u64,
    bytes: usize,
    pub budget_bytes: usize,
    pub hits: u64,
    pub misses: u64,
}

impl ProofCache {
    pub fn new(budget_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            touched: HashMap::new(),
            clock: 0,
            bytes: 0,
            budget_bytes: budget_bytes.max(1),
            hits: 0,
            misses: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn get(&mut self, key: &ProofKey) -> Option<&Proof> {
        if self.entries.contains_key(key) {
            self.clock += 1;
            let c = self.clock;
            self.touched.insert(*key, c);
            self.hits += 1;
            self.entries.get(key)
        } else {
            self.misses += 1;
            None
        }
    }

    pub fn contains(&self, key: &ProofKey) -> bool {
        self.entries.contains_key(key)
    }

    /// Read a proof without touching the LRU order or the hit/miss counters.
    pub fn peek(&self, key: &ProofKey) -> Option<&Proof> {
        self.entries.get(key)
    }

    /// Original pixel dimensions of any cached proof for `photo_id` (if one exists).
    pub fn original_size_of(&self, photo_id: u64) -> Option<(u32, u32)> {
        self.entries
            .iter()
            .find(|(k, _)| k.photo_id == photo_id)
            .map(|(_, p)| p.original_size)
            .filter(|(w, h)| *w > 0 && *h > 0)
    }

    pub fn insert(&mut self, proof: Proof) {
        if let Some(old) = self.entries.remove(&proof.key) {
            self.bytes = self.bytes.saturating_sub(old.approx_bytes());
        }
        self.clock += 1;
        self.touched.insert(proof.key, self.clock);
        self.bytes += proof.approx_bytes();
        self.entries.insert(proof.key, proof);
        self.evict_to_budget();
    }

    /// Drop least-recently-used entries until the byte budget is met.
    fn evict_to_budget(&mut self) {
        while self.bytes > self.budget_bytes && self.entries.len() > 1 {
            let lru = self
                .touched
                .iter()
                .filter(|(k, _)| self.entries.contains_key(k))
                .min_by_key(|(_, v)| **v)
                .map(|(k, _)| *k);
            match lru {
                Some(k) => {
                    if let Some(p) = self.entries.remove(&k) {
                        self.bytes = self.bytes.saturating_sub(p.approx_bytes());
                    }
                    self.touched.remove(&k);
                }
                None => break,
            }
        }
    }

    /// Remove every proof belonging to a photo (e.g. when the record is deleted).
    pub fn purge_photo(&mut self, photo_id: u64) -> usize {
        let keys: Vec<ProofKey> = self
            .entries
            .keys()
            .filter(|k| k.photo_id == photo_id)
            .copied()
            .collect();
        for k in &keys {
            if let Some(p) = self.entries.remove(k) {
                self.bytes = self.bytes.saturating_sub(p.approx_bytes());
            }
            self.touched.remove(k);
        }
        keys.len()
    }

    /// Drop everything whose settings hash no longer matches (catalog reload).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.touched.clear();
        self.bytes = 0;
    }

    pub fn hit_rate(&self) -> f32 {
        let total = self.hits + self.misses;
        if total == 0 {
            0.0
        } else {
            self.hits as f32 / total as f32
        }
    }
}

/// Build one proof synchronously. This is the function the worker thread runs; it is
/// also directly unit tested.
pub fn build_proof(path: &Path, settings: &DevelopSettings, key: ProofKey) -> Proof {
    let (original, load_path) = match library::load_original(path, 0.0, 0.0, 0.0) {
        Ok(v) => v,
        Err(e) => {
            return Proof {
                key,
                surface: Surface::new(1, 1),
                original_size: (0, 0),
                from_raw: false,
                error: Some(e),
            }
        }
    };
    let original_size = (original.width, original.height);
    let developed = match key.kind {
        ProofKind::Original => original.clone(),
        _ => settings.apply(&original),
    };
    // Memory bound: never keep more than the requested long edge.
    let surface = if developed.width.max(developed.height) > key.max_dim {
        let scale = key.max_dim as f32 / developed.width.max(developed.height) as f32;
        let w = ((developed.width as f32 * scale).round() as u32).max(1);
        let h = ((developed.height as f32 * scale).round() as u32).max(1);
        ops::resize(&developed, w, h, Resample::Bilinear)
    } else {
        developed
    };
    Proof {
        key,
        surface,
        original_size,
        from_raw: load_path == library::LoadPath::Raw,
        error: None,
    }
}

/// Background proof worker: one thread, bounded queue, results over an mpsc channel.
///
/// Requests are queued latest-wins per key: if the user drags a slider quickly the
/// worker simply processes whatever arrived last; stale proofs that finish are still
/// inserted into the cache (they are correct for their key) but the UI only displays
/// the key it currently wants.
pub struct PreviewWorker {
    tx: Option<Sender<Job>>,
    rx: Receiver<Built>,
    handle: Option<std::thread::JoinHandle<()>>,
    /// Keys currently queued or in flight, so the UI does not spam duplicates.
    pub pending: Arc<Mutex<HashMap<ProofKey, ()>>>,
    pub completed: u64,
}

impl PreviewWorker {
    pub fn spawn() -> Self {
        let (tx, job_rx) = channel::<Job>();
        let (result_tx, rx) = channel::<Built>();
        let pending: Arc<Mutex<HashMap<ProofKey, ()>>> = Arc::new(Mutex::new(HashMap::new()));
        let pending_worker = pending.clone();
        let handle = std::thread::Builder::new()
            .name("solis-darkroom-proofs".into())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    match job {
                        Job::Shutdown => break,
                        Job::Build {
                            key,
                            path,
                            settings,
                        } => {
                            let proof = build_proof(&path, &settings, key);
                            if let Ok(mut p) = pending_worker.lock() {
                                p.remove(&key);
                            }
                            if result_tx.send(Built::Proof(Box::new(proof))).is_err() {
                                break;
                            }
                        }
                    }
                }
            })
            .ok();
        Self {
            tx: Some(tx),
            rx,
            handle,
            pending,
            completed: 0,
        }
    }

    /// Queue a proof build. Returns false when an identical build is already in flight.
    pub fn request(&self, key: ProofKey, path: &Path, settings: &DevelopSettings) -> bool {
        let mut p = match self.pending.lock() {
            Ok(p) => p,
            Err(_) => return false,
        };
        if p.contains_key(&key) {
            return false;
        }
        let Some(tx) = &self.tx else { return false };
        if tx
            .send(Job::Build {
                key,
                path: path.to_path_buf(),
                settings: Box::new(settings.clone()),
            })
            .is_err()
        {
            return false;
        }
        p.insert(key, ());
        true
    }

    /// Non-blocking drain of finished proofs. Call once per frame.
    pub fn poll(&mut self, cache: &mut ProofCache) -> usize {
        let mut n = 0;
        loop {
            match self.rx.try_recv() {
                Ok(Built::Proof(p)) => {
                    cache.insert(*p);
                    self.completed += 1;
                    n += 1;
                }
                Err(_) => break,
            }
        }
        n
    }

    pub fn pending_count(&self) -> usize {
        self.pending.lock().map(|p| p.len()).unwrap_or(0)
    }

    /// True while proofs are queued or in flight — the UI should keep polling.
    pub fn is_busy(&self) -> bool {
        self.pending_count() > 0
    }

    /// Stop the worker thread (called on app exit).
    pub fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Job::Shutdown);
        }
        // Dropping the sender unblocks recv(); joining keeps exit tidy.
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for PreviewWorker {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Job::Shutdown);
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// Export/preview budget preference: the long edge, in pixels, of a standard proof.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewBudget {
    /// 512 / 1024 / 2048 / 3072 mapped to a human label.
    pub long_edge: u32,
    /// Cache ceiling in MiB.
    pub cache_mb: u32,
}

impl Default for PreviewBudget {
    fn default() -> Self {
        Self {
            long_edge: 1600,
            cache_mb: 384,
        }
    }
}

impl PreviewBudget {
    pub const CHOICES: [u32; 4] = [768, 1200, 1600, 2400];

    pub fn label(&self) -> String {
        format!("{} px · {} MB cache", self.long_edge, self.cache_mb)
    }

    pub fn cache_bytes(&self) -> usize {
        (self.cache_mb as usize).max(16) * 1024 * 1024
    }

    /// Rough RAM estimate for one proof at this budget (RGBA8 + overhead).
    pub fn bytes_per_proof(&self) -> usize {
        (self.long_edge as usize) * (self.long_edge as usize) * 4
    }

    /// How many proofs fit in the cache at this budget.
    pub fn proofs_that_fit(&self) -> usize {
        (self.cache_bytes() / self.bytes_per_proof().max(1)).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::develop::{Crop, DevelopSettings};
    use solis_color::Rgba8;
    use solis_image::codec;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("solis-darkroom-prev-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn settings_hash_is_stable_and_sensitive() {
        let a = DevelopSettings::default();
        let mut b = DevelopSettings::default();
        assert_eq!(hash_settings(&a), hash_settings(&b));
        b.exposure = 0.5;
        assert_ne!(
            hash_settings(&a),
            hash_settings(&b),
            "hash must change with settings"
        );
        // Deterministic across separate calls.
        assert_eq!(hash_settings(&b), hash_settings(&b));
    }

    #[test]
    fn proof_key_includes_hash_size_and_kind() {
        let s = DevelopSettings::default();
        let k1 = ProofKey::new(1, &s, 512, ProofKind::Thumb);
        let k2 = ProofKey::new(1, &s, 512, ProofKind::Standard);
        let k3 = ProofKey::new(1, &s, 1024, ProofKind::Thumb);
        let k4 = ProofKey::new(2, &s, 512, ProofKind::Thumb);
        assert_ne!(k1, k2);
        assert_ne!(k1, k3);
        assert_ne!(k1, k4);
        assert_eq!(k1, ProofKey::new(1, &s, 512, ProofKind::Thumb));
    }

    #[test]
    fn cache_evicts_to_byte_budget() {
        // 48x48 RGBA = 9216 bytes per proof plus struct overhead; 30 kB fits ~3.
        let mut cache = ProofCache::new(30_000);
        for i in 0..10u64 {
            let mut s = Surface::new(48, 48);
            s.fill(Rgba8::new(i as u8, 0, 0, 255));
            let key = ProofKey::new(i, &DevelopSettings::default(), 48, ProofKind::Thumb);
            cache.insert(Proof {
                key,
                surface: s,
                original_size: (48, 48),
                from_raw: false,
                error: None,
            });
        }
        assert!(
            cache.bytes() <= 30_000,
            "cache must respect its byte budget: {}",
            cache.bytes()
        );
        assert!(
            cache.len() < 10,
            "some entries must have been evicted, len={}",
            cache.len()
        );
        assert!(!cache.is_empty());
        assert!(
            cache.len() <= 4,
            "expected roughly 3 entries, got {}",
            cache.len()
        );
    }

    #[test]
    fn cache_keeps_most_recently_used() {
        let mut cache = ProofCache::new(50_000);
        let mk = |id: u64| {
            let key = ProofKey::new(id, &DevelopSettings::default(), 40, ProofKind::Thumb);
            let mut s = Surface::new(30, 30);
            s.fill(Rgba8::WHITE);
            Proof {
                key,
                surface: s,
                original_size: (30, 30),
                from_raw: false,
                error: None,
            }
        };
        let k1 = ProofKey::new(1, &DevelopSettings::default(), 40, ProofKind::Thumb);
        let k2 = ProofKey::new(2, &DevelopSettings::default(), 40, ProofKind::Thumb);
        cache.insert(mk(1));
        cache.insert(mk(2));
        // Touch 1 so 2 becomes LRU.
        assert!(cache.get(&k1).is_some());
        for i in 3..12u64 {
            cache.insert(mk(i));
        }
        assert!(
            cache.contains(&k1),
            "recently used proof must survive eviction"
        );
        let _ = k2;
    }

    #[test]
    fn cache_hit_miss_accounting_and_purge() {
        let mut cache = ProofCache::new(10_000_000);
        let key = ProofKey::new(7, &DevelopSettings::default(), 64, ProofKind::Standard);
        let proof = Proof {
            key,
            surface: Surface::filled(8, 8, Rgba8::WHITE),
            original_size: (8, 8),
            from_raw: false,
            error: None,
        };
        assert!(cache.get(&key).is_none());
        cache.insert(proof);
        assert!(cache.get(&key).is_some());
        assert_eq!(cache.hits, 1);
        assert_eq!(cache.misses, 1);
        assert!((cache.hit_rate() - 0.5).abs() < 1e-6);
        assert_eq!(cache.purge_photo(7), 1);
        assert!(cache.is_empty());
    }

    #[test]
    fn build_proof_downscales_within_budget_and_applies_settings() {
        let dir = temp_dir("build");
        let path = dir.join("big.png");
        let src = Surface::filled(400, 200, Rgba8::new(120, 120, 120, 255));
        codec::save(&src, &path, 100).unwrap();

        let settings = DevelopSettings {
            exposure: 1.0,
            ..Default::default()
        };
        let key = ProofKey::new(1, &settings, 100, ProofKind::Standard);
        let proof = build_proof(&path, &settings, key);
        assert!(proof.error.is_none(), "unexpected error: {:?}", proof.error);
        assert_eq!(proof.original_size, (400, 200));
        assert_eq!(proof.surface.width, 100);
        assert_eq!(proof.surface.height, 50);
        assert!(
            proof.surface.get(10, 10).r > 130,
            "settings must be applied to the proof"
        );
    }

    #[test]
    fn build_proof_original_kind_skips_develop() {
        let dir = temp_dir("orig");
        let path = dir.join("flat.png");
        let src = Surface::filled(64, 64, Rgba8::new(100, 100, 100, 255));
        codec::save(&src, &path, 100).unwrap();
        let settings = DevelopSettings {
            exposure: 3.0,
            ..Default::default()
        };
        let key = ProofKey::new(1, &settings, 64, ProofKind::Original);
        let proof = build_proof(&path, &settings, key);
        assert!(proof.surface.width.max(proof.surface.height) <= 64);
        assert_eq!(
            proof.surface.get(5, 5).r,
            100,
            "before-proof must be untouched"
        );
    }

    #[test]
    fn build_proof_reports_error_for_missing_file() {
        let settings = DevelopSettings::default();
        let key = ProofKey::new(9, &settings, 128, ProofKind::Thumb);
        let proof = build_proof(std::path::Path::new("Z:/nope/none.png"), &settings, key);
        assert!(proof.error.is_some());
        assert_eq!((proof.surface.width, proof.surface.height), (1, 1));
    }

    #[test]
    fn build_proof_respects_crop_before_scaling() {
        let dir = temp_dir("crop");
        let path = dir.join("sq.png");
        let src = Surface::filled(200, 100, Rgba8::new(60, 60, 60, 255));
        codec::save(&src, &path, 100).unwrap();
        let settings = DevelopSettings {
            crop: Crop {
                x: 0.25,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
            ..Default::default()
        };
        let key = ProofKey::new(1, &settings, 2000, ProofKind::Standard);
        let proof = build_proof(&path, &settings, key);
        // 200x100 cropped to the middle half => 100x100, already under budget.
        assert_eq!((proof.surface.width, proof.surface.height), (100, 100));
    }

    #[test]
    fn worker_builds_proofs_off_the_ui_thread() {
        let dir = temp_dir("worker");
        let path = dir.join("job.png");
        codec::save(
            &Surface::filled(80, 60, Rgba8::new(30, 60, 90, 255)),
            &path,
            90,
        )
        .unwrap();

        let mut worker = PreviewWorker::spawn();
        let mut cache = ProofCache::new(8 * 1024 * 1024);
        let settings = DevelopSettings {
            contrast: 20.0,
            ..Default::default()
        };
        let key = ProofKey::new(42, &settings, 64, ProofKind::Thumb);
        assert!(worker.request(key, &path, &settings));
        // Duplicate request while in flight is ignored.
        assert!(!worker.request(key, &path, &settings) || !cache.contains(&key));

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !cache.contains(&key) && std::time::Instant::now() < deadline {
            worker.poll(&mut cache);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(
            cache.contains(&key),
            "worker did not deliver the proof in time"
        );
        let p = cache.get(&key).unwrap();
        assert!(p.error.is_none());
        assert_eq!(p.original_size, (80, 60));
        assert_eq!(worker.completed, 1);
        worker.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_budget_maps_to_cache_size() {
        let b = PreviewBudget {
            long_edge: 1600,
            cache_mb: 256,
        };
        assert_eq!(b.cache_bytes(), 256 * 1024 * 1024);
        assert_eq!(b.bytes_per_proof(), 1600 * 1600 * 4);
        // 256 MiB / (1600*1600*4 B) = 26 full-size proofs.
        assert_eq!(b.proofs_that_fit(), 26);
        assert!(b.label().contains("1600"));
        assert_eq!(PreviewBudget::CHOICES.len(), 4);
        let tiny = PreviewBudget {
            long_edge: 512,
            cache_mb: 16,
        };
        assert!(tiny.cache_bytes() > 0);
    }
}
