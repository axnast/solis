//! On-disk plugin registry: discovers `plugin.json` folders, tracks enabled state.

use crate::host::PluginInstance;
use crate::manifest::Manifest;
use solis_core::{Result, SolisError};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct InstalledPlugin {
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub enabled: bool,
    pub error: Option<String>,
}

impl InstalledPlugin {
    pub fn load(&self) -> Result<PluginInstance> {
        PluginInstance::load_from_dir(&self.dir).map_err(|e| SolisError::other(e.to_string()))
    }
}

#[derive(Debug, Default)]
pub struct PluginRegistry {
    pub plugins: Vec<InstalledPlugin>,
    /// Roots scanned for plugin folders.
    pub roots: Vec<PathBuf>,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add the default per-user plugin directory for an application.
    pub fn with_default_root(mut self, app: &str) -> Self {
        self.roots
            .push(solis_core::settings::config_dir(app).join("plugins"));
        self
    }

    pub fn add_root(&mut self, p: impl Into<PathBuf>) {
        self.roots.push(p.into());
    }

    /// Scan all roots. Invalid plugins are recorded with an error instead of aborting.
    pub fn scan(&mut self) -> usize {
        self.plugins.clear();
        for root in &self.roots {
            let Ok(rd) = std::fs::read_dir(root) else {
                continue;
            };
            for entry in rd.flatten() {
                let dir = entry.path();
                if !dir.is_dir() {
                    continue;
                }
                let manifest_path = dir.join("plugin.json");
                if !manifest_path.is_file() {
                    continue;
                }
                match std::fs::read_to_string(&manifest_path)
                    .map_err(|e| format!("{e}"))
                    .and_then(|s| Manifest::parse(&s))
                {
                    Ok(manifest) => {
                        let enabled = !dir.join(".disabled").exists();
                        self.plugins.push(InstalledPlugin {
                            dir,
                            manifest,
                            enabled,
                            error: None,
                        });
                    }
                    Err(e) => self.plugins.push(InstalledPlugin {
                        dir,
                        manifest: Manifest {
                            id: String::new(),
                            name: "Invalid plugin".into(),
                            version: "-".into(),
                            author: String::new(),
                            description: String::new(),
                            wasm: String::new(),
                            capabilities: Vec::new(),
                            params: Vec::new(),
                            filter_export: "solis_filter".into(),
                            fuel: 0,
                            memory_limit: 0,
                        },
                        enabled: false,
                        error: Some(e),
                    }),
                }
            }
        }
        self.plugins
            .sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
        self.plugins.len()
    }

    pub fn find(&self, id: &str) -> Option<&InstalledPlugin> {
        self.plugins.iter().find(|p| p.manifest.id == id)
    }

    /// Enable/disable a plugin by writing or removing a `.disabled` marker file.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<()> {
        let Some(p) = self.plugins.iter_mut().find(|p| p.manifest.id == id) else {
            return Err(SolisError::NotFound(format!("plugin {id}")));
        };
        let marker = p.dir.join(".disabled");
        if enabled {
            let _ = std::fs::remove_file(&marker);
        } else {
            std::fs::write(&marker, b"disabled")
                .map_err(|e| solis_core::error::io_err(&marker, e))?;
        }
        p.enabled = enabled;
        Ok(())
    }

    /// Copy a plugin folder into the first root (installation).
    pub fn install_from_dir(&mut self, src: &Path) -> Result<String> {
        let json = std::fs::read_to_string(src.join("plugin.json"))
            .map_err(|e| solis_core::error::io_err(src, e))?;
        let manifest = Manifest::parse(&json).map_err(SolisError::invalid)?;
        let root = self
            .roots
            .first()
            .cloned()
            .ok_or_else(|| SolisError::invalid("no plugin root configured"))?;
        let dst = root.join(manifest.id.replace('.', "_"));
        copy_dir(src, &dst)?;
        self.scan();
        Ok(manifest.id)
    }
}

fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst).map_err(|e| solis_core::error::io_err(dst, e))?;
    let rd = std::fs::read_dir(src).map_err(|e| solis_core::error::io_err(src, e))?;
    for entry in rd.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir(&from, &to)?;
        } else {
            std::fs::copy(&from, &to).map_err(|e| solis_core::error::io_err(&from, e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_reports_invalid_manifests() {
        let dir = std::env::temp_dir().join(format!("solis-plugins-{}", std::process::id()));
        let good = dir.join("good");
        let bad = dir.join("bad");
        std::fs::create_dir_all(&good).unwrap();
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(
            good.join("plugin.json"),
            r#"{"id":"org.solis.good","name":"Good","version":"1.0.0","wasm":"a.wasm"}"#,
        )
        .unwrap();
        std::fs::write(bad.join("plugin.json"), "not json").unwrap();
        let mut reg = PluginRegistry::new();
        reg.add_root(&dir);
        assert_eq!(reg.scan(), 2);
        assert!(reg.find("org.solis.good").is_some());
        assert!(reg.plugins.iter().any(|p| p.error.is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
