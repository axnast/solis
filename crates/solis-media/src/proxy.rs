//! Proxy / media cache management.

use crate::ffmpeg::Ffmpeg;
use solis_core::Result;
use std::path::{Path, PathBuf};

/// Cache key derived from file path + size + mtime.
pub fn cache_key(path: &Path) -> String {
    let meta = std::fs::metadata(path).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let mtime = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let s = format!("{}:{}:{}", path.display(), size, mtime);
    let hash = blake3::hash(s.as_bytes());
    hash.to_hex()[..16].to_string()
}

/// Directory holding Solis media caches for an application.
pub fn cache_dir(app: &str) -> PathBuf {
    let p = solis_core::settings::cache_dir(app).join("media");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// Ensure a proxy exists for the given source media, generating it if missing.
pub fn ensure_proxy(ff: &Ffmpeg, src: &Path, max_dim: u32, fps: f64) -> Result<PathBuf> {
    let dir = cache_dir("video");
    let key = cache_key(src);
    let dst = dir.join(format!("{key}_{}p_{:.0}fps.mp4", max_dim, fps));
    if dst.exists() {
        return Ok(dst);
    }
    ff.make_proxy(src, &dst, max_dim, fps)?;
    Ok(dst)
}

/// Total size of cached media in bytes.
pub fn cache_size_bytes(app: &str) -> u64 {
    let dir = cache_dir(app);
    let mut total = 0;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if let Ok(m) = e.metadata() {
                if m.is_file() {
                    total += m.len();
                }
            }
        }
    }
    total
}

/// Delete all cached media (safe: regenerated on demand).
pub fn clear_cache(app: &str) -> Result<()> {
    let dir = cache_dir(app);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| solis_core::error::io_err(&dir, e))?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| solis_core::error::io_err(&dir, e))?;
    Ok(())
}

/// Remove cache entries older than `max_age_days`.
pub fn prune_old_cache(app: &str, max_age_days: u64) -> Result<usize> {
    let dir = cache_dir(app);
    let cutoff =
        std::time::SystemTime::now() - std::time::Duration::from_secs(max_age_days * 86400);
    let mut removed = 0;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if let Ok(m) = e.metadata() {
                if m.is_file()
                    && m.modified().map(|t| t < cutoff).unwrap_or(false)
                    && std::fs::remove_file(&p).is_ok()
                {
                    removed += 1;
                }
            }
        }
    }
    Ok(removed)
}

/// Estimate memory budget for a frame cache given a byte budget.
pub fn frame_cache_entries(frame_w: u32, frame_h: u32, budget_bytes: u64) -> usize {
    let per = (frame_w as u64) * (frame_h as u64) * 4 + 64;
    ((budget_bytes / per.max(1)) as usize).clamp(1, 64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_key_changes_with_path() {
        let a = cache_key(Path::new("a.mp4"));
        let b = cache_key(Path::new("b.mp4"));
        assert_ne!(a, b);
    }
    #[test]
    fn cache_entries_respects_budget() {
        let n = frame_cache_entries(1920, 1080, 64 * 1024 * 1024);
        assert_eq!(n, 8);
    }
}
