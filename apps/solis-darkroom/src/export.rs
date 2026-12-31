//! Export: render selected photos at full resolution with develop settings applied
//! and write JPEG / PNG / TIFF files. Runs in a background worker thread with
//! progress reported through the shell's status bar.

use crate::catalog::Catalog;
use crate::develop::DevelopSettings;
use crate::library;
use serde::{Deserialize, Serialize};
use solis_image::codec::{self, Format};
use solis_image::ops::{self, Resample};
use solis_image::Surface;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Output container formats supported by the export dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ExportFormat {
    #[default]
    Jpeg,
    Png,
    Tiff,
}

impl ExportFormat {
    pub const ALL: [ExportFormat; 3] = [ExportFormat::Jpeg, ExportFormat::Png, ExportFormat::Tiff];

    pub fn name(&self) -> &'static str {
        match self {
            ExportFormat::Jpeg => "JPEG",
            ExportFormat::Png => "PNG",
            ExportFormat::Tiff => "TIFF",
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            ExportFormat::Jpeg => "jpg",
            ExportFormat::Png => "png",
            ExportFormat::Tiff => "tiff",
        }
    }

    pub fn codec_format(&self) -> Format {
        match self {
            ExportFormat::Jpeg => Format::Jpeg,
            ExportFormat::Png => Format::Png,
            ExportFormat::Tiff => Format::Tiff,
        }
    }
}

/// Export options. Stored in the app preferences (as JSON) between sessions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportSettings {
    pub format: ExportFormat,
    /// JPEG quality 1..100 (ignored for lossless formats).
    pub quality: u8,
    /// 0 = keep original size; otherwise the longest edge is limited to this.
    pub max_long_edge: u32,
    /// File name pattern. Supported tokens: `{name}`, `{index}`, `{rating}`.
    pub filename_pattern: String,
    /// Output directory (chosen in the dialog).
    pub output_dir: PathBuf,
    /// Overwrite existing files instead of adding a numeric suffix.
    pub overwrite: bool,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            format: ExportFormat::Jpeg,
            quality: 90,
            max_long_edge: 0,
            filename_pattern: "{name}-{index}".to_string(),
            output_dir: PathBuf::new(),
            overwrite: false,
        }
    }
}

impl ExportSettings {
    /// Clamp values coming from the UI or a hand-edited preferences file.
    pub fn sanitized(&self) -> ExportSettings {
        let mut s = self.clone();
        s.quality = s.quality.clamp(1, 100);
        if s.filename_pattern.trim().is_empty() {
            s.filename_pattern = "{name}-{index}".to_string();
        }
        s
    }
}

/// Resolve the output file name for the `index`-th photo (1-based).
///
/// Tokens:
/// * `{name}`   – source file stem
/// * `{index}`  – 1-based position in the export batch
/// * `{rating}` – star rating 0..5
///
/// Path separators and characters that are illegal in Windows file names are
/// replaced with `_` so the result is always a single, valid file name.
pub fn render_filename(pattern: &str, source_stem: &str, index: usize, rating: u8) -> String {
    let pattern = if pattern.trim().is_empty() {
        "{name}-{index}"
    } else {
        pattern
    };
    let mut name = pattern
        .replace("{name}", source_stem)
        .replace("{index}", &index.to_string())
        .replace("{rating}", &rating.min(5).to_string());
    if name.trim().is_empty() {
        name = format!("{source_stem}-{index}");
    }
    sanitize_filename(&name)
}

/// Replace characters that are not allowed in a file name on any platform.
pub fn sanitize_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => out.push('_'),
            c if (c as u32) < 0x20 => out.push('_'),
            c => out.push(c),
        }
    }
    let trimmed = out.trim().trim_end_matches('.').trim().to_string();
    if trimmed.is_empty() {
        "untitled".to_string()
    } else {
        trimmed
    }
}

/// File stem of a path (lossy, `"photo"` when absent).
pub fn source_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "photo".to_string())
}

/// Pick a unique path inside `dir` for `file_name.ext`, adding `-2`, `-3`… when the
/// file already exists and `overwrite` is false.
pub fn unique_output_path(dir: &Path, file_name: &str, ext: &str, overwrite: bool) -> PathBuf {
    let base = PathBuf::from(dir).join(format!("{file_name}.{ext}"));
    if overwrite || !base.exists() {
        return base;
    }
    for n in 2..10_000u32 {
        let candidate = dir.join(format!("{file_name}-{n}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    base
}

/// Resize so the longest edge is at most `max_long_edge` (0 = unchanged).
pub fn apply_resize(surface: Surface, max_long_edge: u32) -> Surface {
    if max_long_edge == 0 {
        return surface;
    }
    let longest = surface.width.max(surface.height);
    if longest <= max_long_edge {
        return surface;
    }
    let scale = max_long_edge as f32 / longest as f32;
    let w = ((surface.width as f32 * scale).round() as u32).max(1);
    let h = ((surface.height as f32 * scale).round() as u32).max(1);
    ops::resize(&surface, w, h, Resample::Bicubic)
}

/// Render and encode one photo without writing it to disk. Returns (bytes, (w, h)).
pub fn render_export(
    path: &Path,
    settings: &DevelopSettings,
    opts: &ExportSettings,
) -> Result<(Vec<u8>, (u32, u32)), String> {
    let opts = opts.sanitized();
    let (original, _) = library::load_original(path, 0.0, 0.0, 0.0)?;
    let developed = settings.apply(&original);
    let final_surface = apply_resize(developed, opts.max_long_edge);
    let dims = (final_surface.width, final_surface.height);
    let bytes = codec::encode(&final_surface, opts.format.codec_format(), opts.quality)
        .map_err(|e| e.to_string())?;
    Ok((bytes, dims))
}

/// One photo queued for export.
#[derive(Debug, Clone)]
pub struct ExportItem {
    pub path: PathBuf,
    pub stem: String,
    pub rating: u8,
    pub settings: DevelopSettings,
}

/// Aggregate result of an export run.
#[derive(Debug, Clone, Default)]
pub struct ExportSummary {
    pub succeeded: usize,
    pub failed: usize,
    pub total_bytes: u64,
    pub outputs: Vec<PathBuf>,
    pub errors: Vec<String>,
}

/// Build export items from the catalog for the given photo ids, in order.
pub fn collect_items(catalog: &Catalog, ids: &[u64]) -> Vec<ExportItem> {
    let mut out = Vec::new();
    for &id in ids {
        let Some(p) = catalog.get(id) else { continue };
        out.push(ExportItem {
            path: p.path.clone(),
            stem: source_stem(&p.path),
            rating: p.rating,
            settings: p.develop.clone(),
        });
    }
    out
}

/// Run an export synchronously.
///
/// `progress(done, total)` is also the cancellation point: return `false` to stop
/// the run early. The background worker and the tests share this one implementation
/// so both exercise exactly the same file-writing path.
pub fn run_export<F: FnMut(usize, usize) -> bool>(
    items: &[ExportItem],
    opts: &ExportSettings,
    mut progress: F,
) -> ExportSummary {
    let opts = opts.sanitized();
    let mut summary = ExportSummary::default();
    let total = items.len();
    if opts.output_dir.as_os_str().is_empty() {
        summary.failed = total;
        summary.errors.push("no output folder selected".to_string());
        return summary;
    }
    if let Err(e) = std::fs::create_dir_all(&opts.output_dir) {
        summary.failed = total;
        summary
            .errors
            .push(format!("cannot create {}: {e}", opts.output_dir.display()));
        return summary;
    }
    for (i, item) in items.iter().enumerate() {
        if !progress(i, total) {
            summary.failed += total - i;
            summary
                .errors
                .push(format!("cancelled after {i} of {total} file(s)"));
            return summary;
        }
        let stem = render_filename(&opts.filename_pattern, &item.stem, i + 1, item.rating);
        let out_path = unique_output_path(
            &opts.output_dir,
            &stem,
            opts.format.extension(),
            opts.overwrite,
        );
        match render_export(&item.path, &item.settings, &opts) {
            Ok((bytes, (_w, _h))) => {
                if let Err(e) = std::fs::write(&out_path, &bytes) {
                    summary.failed += 1;
                    if summary.errors.len() < 20 {
                        summary.errors.push(format!("{}: {e}", out_path.display()));
                    }
                    continue;
                }
                summary.succeeded += 1;
                summary.total_bytes += bytes.len() as u64;
                summary.outputs.push(out_path);
            }
            Err(e) => {
                summary.failed += 1;
                if summary.errors.len() < 20 {
                    summary.errors.push(format!("{}: {e}", item.path.display()));
                }
            }
        }
    }
    progress(total, total);
    summary
}

/// Messages from the export worker.
pub enum ExportEvent {
    Progress { done: usize, total: usize },
    Finished(Box<ExportSummary>),
}

/// Background export worker (one thread, channel back to the UI).
pub struct ExportWorker {
    rx: Receiver<ExportEvent>,
    cancel: Arc<Mutex<bool>>,
    pub done: usize,
    pub total: usize,
    pub finished: bool,
}

impl ExportWorker {
    /// Spawn the export. Progress and the final summary arrive on `poll`.
    pub fn spawn(items: Vec<ExportItem>, opts: ExportSettings) -> Self {
        let (tx, rx): (Sender<ExportEvent>, Receiver<ExportEvent>) = channel();
        let cancel = Arc::new(Mutex::new(false));
        let cancel_thread = cancel.clone();
        let total = items.len();
        let _ = std::thread::Builder::new()
            .name("solis-darkroom-export".into())
            .spawn(move || {
                let mut reported = 0usize;
                let summary = run_export(&items, &opts, |done, total| {
                    if done != reported {
                        reported = done;
                        let _ = tx.send(ExportEvent::Progress { done, total });
                    }
                    !cancel_thread.lock().map(|c| *c).unwrap_or(false)
                });
                let _ = tx.send(ExportEvent::Progress {
                    done: summary.succeeded,
                    total,
                });
                let _ = tx.send(ExportEvent::Finished(Box::new(summary)));
            });
        Self {
            rx,
            cancel,
            done: 0,
            total,
            finished: false,
        }
    }

    /// Drain pending progress events; returns the summary once finished.
    pub fn poll(&mut self) -> Option<ExportSummary> {
        loop {
            match self.rx.try_recv() {
                Ok(ExportEvent::Progress { done, total }) => {
                    self.done = done;
                    self.total = total;
                }
                Ok(ExportEvent::Finished(s)) => {
                    self.finished = true;
                    self.done = self.total;
                    return Some(*s);
                }
                Err(_) => return None,
            }
        }
    }

    pub fn cancel(&self) {
        if let Ok(mut c) = self.cancel.lock() {
            *c = true;
        }
    }

    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            1.0
        } else {
            (self.done as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solis_color::Rgba8;

    fn temp_dir(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("solis-darkroom-exp-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn filename_pattern_tokens() {
        assert_eq!(
            render_filename("{name}-{index}", "DSC_0042", 3, 4),
            "DSC_0042-3"
        );
        assert_eq!(
            render_filename("{index}_{name}", "beach", 12, 0),
            "12_beach"
        );
        assert_eq!(
            render_filename("out/{name}", "beach", 1, 2),
            "out_beach",
            "path separators must be sanitised"
        );
        assert_eq!(
            render_filename("star{rating}-{name}", "x", 1, 9),
            "star5-x",
            "rating is clamped to 5"
        );
    }

    #[test]
    fn empty_pattern_falls_back_to_default() {
        assert_eq!(render_filename("", "img", 2, 0), "img-2");
        assert_eq!(render_filename("   ", "img", 2, 0), "img-2");
        assert_eq!(render_filename("{index}", "img", 7, 0), "7");
    }

    #[test]
    fn illegal_filename_characters_are_replaced() {
        assert_eq!(
            sanitize_filename("a<b>c:d\"e/f\\g|h?i*j"),
            "a_b_c_d_e_f_g_h_i_j"
        );
        assert_eq!(sanitize_filename("trailing...  "), "trailing");
        assert_eq!(sanitize_filename("   "), "untitled");
    }

    #[test]
    fn extension_per_format() {
        assert_eq!(ExportFormat::Jpeg.extension(), "jpg");
        assert_eq!(ExportFormat::Png.extension(), "png");
        assert_eq!(ExportFormat::Tiff.extension(), "tiff");
        assert_eq!(ExportFormat::Jpeg.codec_format(), Format::Jpeg);
        assert_eq!(ExportFormat::ALL.len(), 3);
    }

    #[test]
    fn unique_output_path_avoids_overwriting() {
        let dir = temp_dir("unique");
        let first = unique_output_path(&dir, "shot-1", "jpg", false);
        assert_eq!(first.file_name().unwrap(), "shot-1.jpg");
        std::fs::write(&first, b"x").unwrap();
        let second = unique_output_path(&dir, "shot-1", "jpg", false);
        assert_eq!(second.file_name().unwrap(), "shot-1-2.jpg");
        std::fs::write(&second, b"x").unwrap();
        let third = unique_output_path(&dir, "shot-1", "jpg", false);
        assert_eq!(third.file_name().unwrap(), "shot-1-3.jpg");
        // With overwrite=true the original name is reused.
        let overwrite = unique_output_path(&dir, "shot-1", "jpg", true);
        assert_eq!(overwrite, first);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_settings_are_sanitized() {
        let s = ExportSettings {
            quality: 0,
            filename_pattern: "".into(),
            ..Default::default()
        };
        let s = s.sanitized();
        assert_eq!(s.quality, 1);
        assert_eq!(s.filename_pattern, "{name}-{index}");
        let s2 = ExportSettings {
            quality: 250,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(s2.quality, 100);
    }

    #[test]
    fn resize_limits_long_edge_and_preserves_aspect() {
        let s = Surface::filled(400, 200, Rgba8::WHITE);
        let r = apply_resize(s.clone(), 100);
        assert_eq!((r.width, r.height), (100, 50));
        // No-op when already small enough or max is 0.
        let same = apply_resize(s.clone(), 1000);
        assert_eq!((same.width, same.height), (400, 200));
        let unchanged = apply_resize(s, 0);
        assert_eq!((unchanged.width, unchanged.height), (400, 200));
    }

    #[test]
    fn run_export_writes_real_files_with_settings_applied() {
        let dir = temp_dir("run");
        let src_dir = dir.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        let a = src_dir.join("alpha.png");
        let b = src_dir.join("beta.png");
        codec::save(
            &Surface::filled(120, 80, Rgba8::new(100, 100, 100, 255)),
            &a,
            100,
        )
        .unwrap();
        codec::save(
            &Surface::filled(60, 60, Rgba8::new(200, 50, 50, 255)),
            &b,
            100,
        )
        .unwrap();

        let mut catalog = Catalog::default();
        let id_a = catalog.import_file(&a, Default::default(), 0).unwrap();
        let id_b = catalog.import_file(&b, Default::default(), 0).unwrap();
        catalog.get_mut(id_a).unwrap().develop.exposure = 1.0;
        catalog.get_mut(id_b).unwrap().set_rating(4);

        let items = collect_items(&catalog, &[id_a, id_b]);
        let out_dir = dir.join("out");
        let opts = ExportSettings {
            format: ExportFormat::Png,
            quality: 90,
            max_long_edge: 60,
            filename_pattern: "{name}-{index}".into(),
            output_dir: out_dir.clone(),
            overwrite: true,
        };
        let mut ticks = Vec::new();
        let summary = run_export(&items, &opts, |done, total| {
            ticks.push((done, total));
            true
        });
        assert_eq!(summary.succeeded, 2, "errors: {:?}", summary.errors);
        assert_eq!(summary.failed, 0);
        assert_eq!(ticks.first(), Some(&(0, 2)));
        assert_eq!(ticks.last(), Some(&(2, 2)));

        let out_a = out_dir.join("alpha-1.png");
        let out_b = out_dir.join("beta-2.png");
        assert!(out_a.exists() && out_b.exists());
        assert_eq!(summary.outputs, vec![out_a.clone(), out_b.clone()]);
        let meta_a = std::fs::metadata(&out_a).unwrap().len() as usize;
        assert_eq!(
            summary.total_bytes as usize,
            meta_a + std::fs::metadata(&out_b).unwrap().len() as usize
        );

        // Resized to 60px long edge and exposure applied to alpha only.
        let dec_a = codec::load(&out_a).unwrap();
        assert_eq!((dec_a.width, dec_a.height), (60, 40));
        assert!(
            dec_a.get(10, 10).r > 130,
            "exposure must be baked into the export, got {:?}",
            dec_a.get(10, 10)
        );
        let dec_b = codec::load(&out_b).unwrap();
        assert_eq!((dec_b.width, dec_b.height), (60, 60));
        assert_eq!(
            dec_b.get(5, 5).r,
            200,
            "untouched photo must keep its pixels"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_supports_jpeg_and_tiff() {
        let dir = temp_dir("formats");
        let src = dir.join("pic.png");
        codec::save(
            &Surface::filled(40, 30, Rgba8::new(90, 140, 200, 255)),
            &src,
            100,
        )
        .unwrap();
        let mut catalog = Catalog::default();
        let id = catalog.import_file(&src, Default::default(), 0).unwrap();
        let items = collect_items(&catalog, &[id]);

        for fmt in [ExportFormat::Jpeg, ExportFormat::Tiff] {
            let out_dir = dir.join(fmt.extension());
            let opts = ExportSettings {
                format: fmt,
                output_dir: out_dir.clone(),
                overwrite: true,
                quality: 80,
                ..Default::default()
            };
            let summary = run_export(&items, &opts, |_, _| true);
            assert_eq!(
                summary.succeeded, 1,
                "{:?} errors: {:?}",
                fmt, summary.errors
            );
            let p = out_dir.join(format!("pic-1.{}", fmt.extension()));
            assert!(p.exists());
            assert!(
                std::fs::metadata(&p).unwrap().len() > 50,
                "output should contain real encoded bytes"
            );
            let back = codec::load(&p).unwrap();
            assert_eq!((back.width, back.height), (40, 30));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_reports_missing_sources_without_aborting() {
        let dir = temp_dir("missing");
        let good = dir.join("good.png");
        codec::save(&Surface::filled(20, 20, Rgba8::WHITE), &good, 100).unwrap();
        let mut catalog = Catalog::default();
        let a = catalog.import_file(&good, Default::default(), 0).unwrap();
        let b = catalog
            .import_file(&dir.join("gone.png"), Default::default(), 0)
            .unwrap();
        let items = collect_items(&catalog, &[a, b]);
        let opts = ExportSettings {
            format: ExportFormat::Png,
            output_dir: dir.join("out"),
            overwrite: true,
            ..Default::default()
        };
        let summary = run_export(&items, &opts, |_, _| true);
        assert_eq!(summary.succeeded, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.errors.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_stops_when_the_caller_cancels() {
        let dir = temp_dir("cancel");
        let mut items = Vec::new();
        for i in 0..4 {
            let p = dir.join(format!("c{i}.png"));
            codec::save(&Surface::filled(16, 16, Rgba8::WHITE), &p, 100).unwrap();
            items.push(ExportItem {
                path: p,
                stem: format!("c{i}"),
                rating: 0,
                settings: DevelopSettings::default(),
            });
        }
        let opts = ExportSettings {
            format: ExportFormat::Png,
            output_dir: dir.join("out"),
            overwrite: true,
            ..Default::default()
        };
        let mut calls = 0;
        let summary = run_export(&items, &opts, |done, _total| {
            calls += 1;
            // Allow the first file, then stop.
            done == 0
        });
        assert_eq!(
            summary.succeeded, 1,
            "only the file before the cancel is written"
        );
        assert_eq!(
            summary.failed, 3,
            "the remaining files are reported as not exported"
        );
        assert!(
            summary.errors.iter().any(|e| e.contains("cancelled")),
            "errors: {:?}",
            summary.errors
        );
        assert_eq!(calls, 2);
        assert_eq!(std::fs::read_dir(dir.join("out")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_without_output_dir_fails_cleanly() {
        let items = vec![ExportItem {
            path: PathBuf::from("x.png"),
            stem: "x".into(),
            rating: 0,
            settings: DevelopSettings::default(),
        }];
        let summary = run_export(&items, &ExportSettings::default(), |_, _| true);
        assert_eq!(summary.succeeded, 0);
        assert_eq!(summary.failed, 1);
        assert!(summary.errors[0].contains("no output folder"));
    }

    #[test]
    fn background_worker_exports_and_reports_summary() {
        let dir = temp_dir("worker");
        let src = dir.join("w.png");
        codec::save(
            &Surface::filled(50, 40, Rgba8::new(10, 200, 30, 255)),
            &src,
            100,
        )
        .unwrap();
        let mut catalog = Catalog::default();
        let id = catalog.import_file(&src, Default::default(), 0).unwrap();
        let items = collect_items(&catalog, &[id]);
        let opts = ExportSettings {
            format: ExportFormat::Jpeg,
            quality: 85,
            output_dir: dir.join("out"),
            overwrite: true,
            ..Default::default()
        };
        let mut worker = ExportWorker::spawn(items, opts);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let mut summary = None;
        while summary.is_none() && std::time::Instant::now() < deadline {
            summary = worker.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let summary = summary.expect("worker did not finish in time");
        assert_eq!(summary.succeeded, 1, "errors: {:?}", summary.errors);
        assert!(dir.join("out").join("w-1.jpg").exists());
        assert!(worker.finished);
        assert!((worker.fraction() - 1.0).abs() < 1e-6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_settings_serde_roundtrip() {
        let s = ExportSettings {
            format: ExportFormat::Tiff,
            quality: 77,
            max_long_edge: 2048,
            filename_pattern: "{name}_{rating}".into(),
            output_dir: PathBuf::from("C:/out"),
            overwrite: true,
        };
        let json = serde_json::to_string(&s).unwrap();
        let back: ExportSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(s, back);
    }
}
