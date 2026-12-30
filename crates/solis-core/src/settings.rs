//! Per-application persistent settings (JSON, atomic writes, versioned).

use crate::error::{read_file, write_file_atomic, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Global resource budget shared by all Solis applications (stored once per user).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ResourceBudget {
    /// Share of CPU threads Solis may use, in permille (1000 = all cores).
    pub cpu_share_permille: u16,
    /// Soft RAM ceiling for caches, in MiB. 0 = automatic.
    pub ram_cache_mb: u32,
    /// Quality mode: 0 = performance, 1 = balanced, 2 = quality.
    pub quality_mode: u8,
    /// Enable GPU acceleration when available.
    pub gpu_acceleration: bool,
    /// Maximum simultaneous heavy jobs across applications.
    pub max_heavy_jobs: u8,
}

impl Default for ResourceBudget {
    fn default() -> Self {
        Self {
            cpu_share_permille: 750,
            ram_cache_mb: 512,
            quality_mode: 1,
            gpu_acceleration: true,
            max_heavy_jobs: 2,
        }
    }
}

/// Common settings shared by every application.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppSettings {
    pub schema_version: u32,
    pub theme: ThemeChoice,
    pub ui_scale: f32,
    pub autosave_interval_secs: u32,
    pub autosave_enabled: bool,
    pub undo_depth: u32,
    pub recent_files: Vec<PathBuf>,
    pub offline_mode: bool,
    pub telemetry: bool,
    pub budget: ResourceBudget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ThemeChoice {
    Dark,
    Light,
    HighContrast,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            theme: ThemeChoice::Dark,
            ui_scale: 1.0,
            autosave_interval_secs: 120,
            autosave_enabled: true,
            undo_depth: 64,
            recent_files: Vec::new(),
            offline_mode: true,
            telemetry: false,
            budget: ResourceBudget::default(),
        }
    }
}

/// Load JSON settings, falling back to defaults when missing or corrupt.
pub fn load_settings<T: DeserializeOwned + Default>(path: &Path) -> T {
    match read_file(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => T::default(),
    }
}

pub fn save_settings<T: Serialize>(path: &Path, settings: &T) -> Result<()> {
    let data = serde_json::to_vec_pretty(settings)?;
    write_file_atomic(path, &data)
}

/// Configuration directory for an application (created on demand).
pub fn config_dir(app: &str) -> PathBuf {
    if let Some(dirs) = directories::ProjectDirs::from("org", "Solis", app) {
        dirs.config_dir().to_path_buf()
    } else {
        std::env::temp_dir().join("solis-config").join(app)
    }
}

/// Cache directory for an application.
pub fn cache_dir(app: &str) -> PathBuf {
    if let Some(dirs) = directories::ProjectDirs::from("org", "Solis", app) {
        dirs.cache_dir().to_path_buf()
    } else {
        std::env::temp_dir().join("solis-cache").join(app)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_roundtrip() {
        let dir = std::env::temp_dir().join(format!("solis-test-{}", std::process::id()));
        let path = dir.join("s.json");
        let s = AppSettings::default();
        save_settings(&path, &s).unwrap();
        let s2: AppSettings = load_settings(&path);
        assert_eq!(s2.undo_depth, s.undo_depth);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
