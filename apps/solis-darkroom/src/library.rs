//! Library plumbing: recursive folder scanning, metadata extraction, and
//! loading/decoding originals (raster via the codec, RAW via the RAW path).

use crate::catalog::CaptureMeta;
use solis_image::codec;
use solis_image::exif;
use solis_image::raw;
use solis_image::Surface;
use std::path::{Path, PathBuf};

/// Extensions Darkroom treats as importable photos (raster formats the shared codec
/// decodes, plus camera RAW extensions handled by `solis_image::raw`).
pub const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif", "webp", "qoi", "tga", "exr", "hdr", "pnm",
    "ppm", "pgm", "simg",
];

pub fn is_supported_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let ext = ext.to_ascii_lowercase();
    raw::is_raw_extension(&ext) || IMAGE_EXTENSIONS.contains(&ext.as_str())
}

pub fn is_raw_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| raw::is_raw_extension(&e.to_ascii_lowercase()))
        .unwrap_or(false)
}

/// Recursively collect supported image files under `root`.
///
/// Results are sorted by path so import order is deterministic. Symlinked
/// directories are followed but depth is capped to avoid cycles. Unreadable
/// directories are skipped (and reported through the returned error list).
pub fn scan_folder(root: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let mut files = Vec::new();
    let mut errors = Vec::new();
    scan_into(root, 0, &mut files, &mut errors);
    files.sort_by(|a, b| {
        a.to_string_lossy()
            .to_lowercase()
            .cmp(&b.to_string_lossy().to_lowercase())
    });
    files.dedup();
    (files, errors)
}

const MAX_SCAN_DEPTH: usize = 24;

fn scan_into(dir: &Path, depth: usize, files: &mut Vec<PathBuf>, errors: &mut Vec<String>) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            if errors.len() < 50 {
                errors.push(format!("{}: {e}", dir.display()));
            }
            return;
        }
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let ft = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if ft.is_dir() {
            scan_into(&path, depth + 1, files, errors);
        } else if ft.is_file() && is_supported_extension(&path) {
            files.push(path);
        }
    }
}

/// Turn a set of user-dropped paths into a file list: folders are scanned
/// recursively, supported files are kept, everything else is ignored.
pub fn expand_paths(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<String>) {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for p in paths {
        if p.is_dir() {
            let (mut f, mut e) = scan_folder(p);
            out.append(&mut f);
            errors.append(&mut e);
        } else if p.is_file() && is_supported_extension(p) {
            out.push(p.clone());
        }
    }
    out.sort_by(|a, b| {
        a.to_string_lossy()
            .to_lowercase()
            .cmp(&b.to_string_lossy().to_lowercase())
    });
    out.dedup();
    (out, errors)
}

/// Extract capture metadata for one file.
///
/// For raster images this reads EXIF from the bytes and takes dimensions from EXIF
/// when present. For RAW files the camera make/model is filled from the RAW header
/// and EXIF is not parsed (the shared RAW path does not expose it).
pub fn read_capture_meta(path: &Path) -> Result<CaptureMeta, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{e}"))?;
    let is_raw = is_raw_path(path);
    if is_raw {
        let raw_img = raw::decode_raw(&bytes).map_err(|e| e.to_string())?;
        return Ok(CaptureMeta {
            camera: Some(raw_img.camera.clone()).filter(|c| !c.trim().is_empty()),
            iso: if raw_img.iso > 0 {
                Some(raw_img.iso)
            } else {
                None
            },
            width: raw_img.width,
            height: raw_img.height,
            is_raw: true,
            ..Default::default()
        });
    }
    let meta = exif::read_meta(&bytes).map_err(|e| e.to_string())?;
    let camera = match (&meta.camera_make, &meta.camera_model) {
        (Some(make), Some(model)) => Some(format!("{make} {model}").trim().to_string()),
        (None, Some(model)) => Some(model.clone()),
        (Some(make), None) => Some(make.clone()),
        (None, None) => None,
    };
    // EXIF is often absent (PNG, WebP, screenshots, files re-saved by other
    // editors). Fall back to the container header so the catalog always has real
    // dimensions to sort, filter and lay out a grid with.
    let (width, height) = if meta.width > 0 && meta.height > 0 {
        (meta.width, meta.height)
    } else {
        codec::probe_dimensions(&bytes).unwrap_or((0, 0))
    };
    Ok(CaptureMeta {
        camera,
        lens: meta.lens.clone(),
        iso: meta.iso,
        exposure_time: meta.exposure_time.clone(),
        f_number: meta.f_number.clone(),
        focal_length: meta.focal_length.clone(),
        date_time: meta.date_time.clone(),
        width,
        height,
        is_raw: false,
    })
}

/// Why a load used the RAW path, for honest UI reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadPath {
    Raster,
    Raw,
}

/// Decode an original file into an sRGB [`Surface`].
///
/// * Raster files go through `solis_image::codec::load` and get EXIF orientation
///   applied (so proofs and exports are upright).
/// * RAW files go through `solis_image::raw::decode_raw` + `RawImage::develop`.
///   The RAW's own base exposure/WB is baked in; the Darkroom develop stack is then
///   applied on top as an sRGB edit.
///
/// `raw_exposure` / `raw_temp` / `raw_tint` are the base RAW development values.
pub fn load_original(
    path: &Path,
    raw_exposure: f32,
    raw_temp: f32,
    raw_tint: f32,
) -> Result<(Surface, LoadPath), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if is_raw_path(path) {
        let raw_img = raw::decode_raw(&bytes).map_err(|e| format!("RAW decode failed: {e}"))?;
        let s = raw_img.develop(raw_exposure, raw_temp, raw_tint);
        return Ok((s, LoadPath::Raw));
    }
    let surface = codec::load(path).map_err(|e| e.to_string())?;
    // EXIF orientation (cheap: only a container scan).
    let meta = exif::read_meta(&bytes).unwrap_or_default();
    let oriented = if meta.orientation > 1 {
        solis_image::ops::apply_orientation(&surface, meta.orientation)
    } else {
        surface
    };
    Ok((oriented, LoadPath::Raster))
}

/// One probed file ready to be imported into the catalog.
pub struct ProbedFile {
    pub path: PathBuf,
    pub meta: Result<CaptureMeta, String>,
    pub bytes: u64,
}

/// Probe a batch of files (metadata + size) with progress callbacks. Runs inside the
/// import worker thread; the catalog itself is only mutated on the UI thread.
pub fn probe_batch<F: FnMut(usize, usize)>(paths: &[PathBuf], mut progress: F) -> Vec<ProbedFile> {
    let total = paths.len();
    let mut out = Vec::with_capacity(total);
    for (i, p) in paths.iter().enumerate() {
        progress(i, total);
        let bytes = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let meta = read_capture_meta(p);
        out.push(ProbedFile {
            path: p.clone(),
            meta,
            bytes,
        });
    }
    progress(total, total);
    out
}

/// Messages from the background import thread.
pub enum ImportEvent {
    Progress {
        done: usize,
        total: usize,
    },
    Finished {
        files: Vec<ProbedFile>,
        errors: Vec<String>,
    },
}

/// Background import scanner: walks dropped/selected paths, reads metadata, and
/// sends the results back to the UI thread for insertion into the catalog.
pub struct ImportWorker {
    rx: std::sync::mpsc::Receiver<ImportEvent>,
    pub done: usize,
    pub total: usize,
    pub finished: bool,
    /// Directories or files that could not be read while walking the import paths.
    pub scan_errors: Vec<String>,
}

impl ImportWorker {
    pub fn spawn(paths: Vec<PathBuf>) -> Self {
        let (tx, rx) = std::sync::mpsc::channel::<ImportEvent>();
        let total = paths.len();
        let _ = std::thread::Builder::new()
            .name("solis-darkroom-import".into())
            .spawn(move || {
                let (files, errors) = expand_paths(&paths);
                let n = files.len();
                let _ = tx.send(ImportEvent::Progress { done: 0, total: n });
                let probed = probe_batch(&files, |done, total| {
                    if done % 4 == 0 {
                        let _ = tx.send(ImportEvent::Progress { done, total });
                    }
                });
                let _ = tx.send(ImportEvent::Finished {
                    files: probed,
                    errors,
                });
            });
        Self {
            rx,
            done: 0,
            total,
            finished: false,
            scan_errors: Vec::new(),
        }
    }

    /// Poll for progress; returns the probed files when the scan has finished.
    pub fn poll(&mut self) -> Option<Vec<ProbedFile>> {
        loop {
            match self.rx.try_recv() {
                Ok(ImportEvent::Progress { done, total }) => {
                    self.done = done;
                    self.total = total;
                }
                Ok(ImportEvent::Finished { files, errors }) => {
                    self.finished = true;
                    self.scan_errors = errors;
                    return Some(files);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.finished = true;
                    return None;
                }
            }
        }
    }
}

/// Human readable byte size (binary units).
pub fn format_bytes(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else if n < 1024 * 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", n as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solis_color::Rgba8;

    fn temp_dir(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("solis-darkroom-lib-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write_png(path: &Path, w: u32, h: u32) {
        let s = Surface::filled(w, h, Rgba8::new(10, 20, 30, 255));
        codec::save(&s, path, 90).unwrap();
    }

    #[test]
    fn supported_extensions_cover_raster_and_raw() {
        assert!(is_supported_extension(Path::new("a/b.JPG")));
        assert!(is_supported_extension(Path::new("a/b.png")));
        assert!(is_supported_extension(Path::new("a/b.dng")));
        assert!(is_supported_extension(Path::new("a/b.CR2")));
        assert!(!is_supported_extension(Path::new("a/b.txt")));
        assert!(!is_supported_extension(Path::new("a/noext")));
        assert!(is_raw_path(Path::new("x.NEF")));
        assert!(!is_raw_path(Path::new("x.jpg")));
    }

    #[test]
    fn scan_folder_is_recursive_sorted_and_filters() {
        let dir = temp_dir("scan");
        std::fs::create_dir_all(dir.join("sub/deeper")).unwrap();
        write_png(&dir.join("b.png"), 4, 4);
        write_png(&dir.join("sub/a.png"), 4, 4);
        write_png(&dir.join("sub/deeper/c.png"), 4, 4);
        std::fs::write(dir.join("notes.txt"), b"ignore me").unwrap();
        std::fs::write(dir.join("sub/fake.jpg"), b"not an image").unwrap(); // still an image by extension

        let (files, errors) = scan_folder(&dir);
        assert!(errors.is_empty());
        let names: Vec<String> = files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        // Sorted by full path: <root>/b.png sorts before <root>/sub/... on every platform.
        assert_eq!(names, vec!["b.png", "a.png", "c.png", "fake.jpg"]);
        let lowered: Vec<String> = files
            .iter()
            .map(|p| p.to_string_lossy().to_lowercase())
            .collect();
        let mut sorted = lowered.clone();
        sorted.sort();
        assert_eq!(lowered, sorted, "scan results must be sorted by path");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_missing_folder_reports_error() {
        let (files, errors) = scan_folder(Path::new("Z:/this/folder/does/not/exist/anywhere"));
        assert!(files.is_empty());
        assert_eq!(errors.len(), 1);
    }

    #[test]
    fn expand_paths_handles_mixed_file_and_folder() {
        let dir = temp_dir("expand");
        write_png(&dir.join("one.png"), 3, 3);
        write_png(&dir.join("two.png"), 3, 3);
        let other = dir.join("loose.png");
        write_png(&other, 3, 3);
        let (files, _) = expand_paths(&[dir.clone(), other.clone(), PathBuf::from("nope.txt")]);
        assert_eq!(files.len(), 3);
        assert!(files.contains(&other));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_original_reads_saved_png_dimensions_and_pixels() {
        let dir = temp_dir("load");
        let p = dir.join("img.png");
        let src = Surface::filled(7, 5, Rgba8::new(200, 100, 50, 255));
        codec::save(&src, &p, 100).unwrap();
        let (loaded, path) = load_original(&p, 0.0, 0.0, 0.0).unwrap();
        assert_eq!(path, LoadPath::Raster);
        assert_eq!((loaded.width, loaded.height), (7, 5));
        assert_eq!(loaded.get(3, 3), Rgba8::new(200, 100, 50, 255));
        let meta = read_capture_meta(&p).unwrap();
        assert!(!meta.is_raw);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_raw_reports_error_instead_of_panicking() {
        let dir = temp_dir("badraw");
        let p = dir.join("broken.dng");
        std::fs::write(&p, b"this is not a raw file").unwrap();
        let err = load_original(&p, 0.0, 0.0, 0.0).unwrap_err();
        assert!(err.contains("RAW decode failed"), "unexpected error: {err}");
        assert!(read_capture_meta(&p).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn format_bytes_units() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024), "3.0 MB");
    }
}
