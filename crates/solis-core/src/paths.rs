//! Application data locations and scratch management.

use std::path::{Path, PathBuf};

/// Root data directory (`%APPDATA%/Solis` on Windows, `~/.local/share/solis` elsewhere).
pub fn data_root() -> PathBuf {
    if let Some(dirs) = directories::ProjectDirs::from("org", "Solis", "Solis") {
        dirs.data_dir().to_path_buf()
    } else {
        std::env::temp_dir().join("solis-data")
    }
}

pub fn ensure_dir(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(path)?;
    Ok(path.to_path_buf())
}

/// Scratch directory that is safe to delete between sessions.
pub fn scratch_dir(app: &str) -> PathBuf {
    let p = data_root().join("scratch").join(app);
    let _ = std::fs::create_dir_all(&p);
    p
}

/// Human-readable byte formatting used in status bars.
pub fn format_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} {}", n, UNITS[i])
    } else {
        format!("{:.1} {}", v, UNITS[i])
    }
}

/// File extension helper (lowercase, no dot).
pub fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bytes_fmt() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
    }
}
