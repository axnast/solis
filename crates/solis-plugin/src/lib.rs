//! Solis Plugin SDK — sandboxed WebAssembly plugins.
//!
//! # Security model
//! * Plugins are WebAssembly modules executed by the pure-Rust `wasmi` interpreter.
//! * No WASI imports are linked by default, so a plugin has **no** filesystem, network,
//!   environment or clock access unless the host explicitly grants it through
//!   [`Capability`] flags in the manifest.
//! * Every plugin runs with a memory cap (default 64 MiB), a table cap, a bounded stack
//!   and a **fuel budget** (default 2 billion instructions) so a malicious or buggy
//!   plugin cannot hang or exhaust the machine.
//! * Plugins are pure functions over image buffers for filters, or pure numeric
//!   functions for automation scripts.
//!
//! # ABI (version 1)
//! A filter plugin exports:
//! * `memory` — its linear memory.
//! * `solis_alloc(size: i32) -> i32` — allocate `size` bytes, return pointer.
//! * `solis_filter(ptr: i32, len: i32, w: i32, h: i32, params_ptr: i32, params_len: i32) -> i32`
//!   — transform `len = w*h*4` RGBA8 bytes in place at `ptr`; returns 0 on success.
//! * `solis_free(ptr: i32, size: i32)` — optional.
//!
//! The host copies the image into the plugin's memory, calls the export, and copies
//! the result back. Because the plugin never sees host memory, it cannot corrupt the
//! host process.

pub mod abi;
pub mod host;
pub mod manifest;
pub mod registry;

pub use abi::{PluginError, PluginInfo};
pub use host::{run_filter, run_filter_chain, PluginInstance, SandboxLimits};
pub use manifest::{Capability, Manifest, ParamSpec};
pub use registry::{InstalledPlugin, PluginRegistry};
