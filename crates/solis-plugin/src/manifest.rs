//! Plugin manifest (`plugin.json`) and capability declarations.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Capabilities a plugin may request. Nothing is granted unless listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    /// Pure image-buffer filter (no host resources beyond the buffer passed in).
    ImageFilter,
    /// Pure numeric automation function (no host resources).
    Automation,
    /// Reserved: read files inside the user's chosen folders (not granted in v1).
    ReadUserFiles,
    /// Reserved: write files (not granted in v1).
    WriteUserFiles,
}

/// A configurable parameter exposed by a plugin, rendered as a slider in the host UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParamSpec {
    pub name: String,
    pub label: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    #[serde(default)]
    pub step: f32,
}

impl ParamSpec {
    pub fn clamp(&self, v: f32) -> f32 {
        v.clamp(self.min, self.max)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    /// Reverse-DNS identifier, e.g. `org.example.thermal`.
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    /// Path to the `.wasm` file, relative to the manifest.
    pub wasm: String,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    #[serde(default)]
    pub params: Vec<ParamSpec>,
    /// Exported function name for filters (default `solis_filter`).
    #[serde(default = "default_filter_export")]
    pub filter_export: String,
    /// Maximum fuel (instructions) for a single invocation.
    #[serde(default = "default_fuel")]
    pub fuel: u64,
    /// Maximum linear memory in bytes.
    #[serde(default = "default_memory")]
    pub memory_limit: usize,
}

fn default_filter_export() -> String {
    "solis_filter".into()
}
fn default_fuel() -> u64 {
    2_000_000_000
}
fn default_memory() -> usize {
    64 * 1024 * 1024
}

impl Manifest {
    pub fn parse(json: &str) -> Result<Self, String> {
        let m: Manifest =
            serde_json::from_str(json).map_err(|e| format!("manifest parse error: {e}"))?;
        m.validate()?;
        Ok(m)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() || !self.id.contains('.') {
            return Err("manifest id must be reverse-DNS (e.g. org.example.name)".into());
        }
        if self.name.trim().is_empty() {
            return Err("manifest name is required".into());
        }
        if self.wasm.is_empty() {
            return Err("manifest wasm path is required".into());
        }
        if self.memory_limit < 64 * 1024 || self.memory_limit > 1024 * 1024 * 1024 {
            return Err("memory_limit must be between 64 KiB and 1 GiB".into());
        }
        if self.fuel == 0 || self.fuel > 100_000_000_000 {
            return Err("fuel must be between 1 and 100 billion".into());
        }
        for p in &self.params {
            if p.min > p.max {
                return Err(format!("param {} has min > max", p.name));
            }
        }
        Ok(())
    }

    /// Default parameter values keyed by parameter name.
    pub fn default_params(&self) -> BTreeMap<String, f32> {
        self.params
            .iter()
            .map(|p| (p.name.clone(), p.default))
            .collect()
    }

    pub fn has_capability(&self, c: Capability) -> bool {
        self.capabilities.contains(&c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_manifest() {
        let json = r#"{
            "id": "org.solis.invert",
            "name": "Invert",
            "version": "1.0.0",
            "wasm": "invert.wasm",
            "capabilities": ["image_filter"],
            "params": [{"name": "amount", "label": "Amount", "min": 0.0, "max": 1.0, "default": 1.0, "step": 0.05}]
        }"#;
        let m = Manifest::parse(json).unwrap();
        assert_eq!(m.id, "org.solis.invert");
        assert!(m.has_capability(Capability::ImageFilter));
        assert_eq!(m.filter_export, "solis_filter");
        assert_eq!(m.fuel, 2_000_000_000);
        assert_eq!(m.default_params()["amount"], 1.0);
    }

    #[test]
    fn rejects_bad_id() {
        let json = r#"{"id":"bad","name":"x","version":"1","wasm":"a.wasm"}"#;
        assert!(Manifest::parse(json).is_err());
    }
}
