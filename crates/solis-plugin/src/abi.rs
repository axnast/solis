//! ABI types shared by host and plugin SDK.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginError {
    Load(String),
    Manifest(String),
    Sandbox(String),
    Trap(String),
    FuelExhausted,
    MemoryLimit,
    MissingExport(String),
    CapabilityDenied(String),
    BadBuffer(String),
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PluginError::Load(s) => write!(f, "plugin load failed: {s}"),
            PluginError::Manifest(s) => write!(f, "manifest error: {s}"),
            PluginError::Sandbox(s) => write!(f, "sandbox error: {s}"),
            PluginError::Trap(s) => write!(f, "plugin trapped: {s}"),
            PluginError::FuelExhausted => {
                write!(f, "plugin exceeded its instruction (fuel) budget")
            }
            PluginError::MemoryLimit => write!(f, "plugin exceeded its memory budget"),
            PluginError::MissingExport(s) => write!(f, "plugin is missing required export `{s}`"),
            PluginError::CapabilityDenied(s) => write!(f, "capability denied: {s}"),
            PluginError::BadBuffer(s) => write!(f, "bad buffer: {s}"),
        }
    }
}

impl std::error::Error for PluginError {}

/// Metadata returned by `solis_describe()` when a plugin exports it (optional).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginInfo {
    pub name: String,
    pub version: String,
    pub abi_version: u32,
}

/// Current plugin ABI version.
pub const ABI_VERSION: u32 = 1;

/// Parameter block passed to `solis_filter`.
///
/// Layout in plugin memory (little-endian):
/// `[f32; params.len()]` followed by `[u8; 64]` UTF-8 name table entries? No — keep it
/// simple and stable: params are passed in the order declared by the manifest, as f32s.
pub fn encode_params(params: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(params.len() * 4);
    for p in params {
        out.extend_from_slice(&p.to_le_bytes());
    }
    out
}

/// Decode a little-endian f32 parameter block.
pub fn decode_params(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn params_roundtrip() {
        let v = vec![0.0, 0.5, -3.25, 1e6];
        assert_eq!(decode_params(&encode_params(&v)), v);
    }
}
