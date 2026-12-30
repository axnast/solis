//! Solis Core — shared, application-agnostic foundation for the Solis ecosystem.
//!
//! Design goals: zero background threads unless explicitly requested, bounded memory,
//! offline-only behaviour, and small compile-time footprint (no async runtime required).

pub mod error;
pub mod undo;
pub mod jobs;
pub mod settings;
pub mod paths;
pub mod autosave;
pub mod shortcuts;
pub mod recent;
pub mod units;

pub use error::{SolisError, Result};

/// Ecosystem version, surfaced in every application's About panel.
pub const ECOSYSTEM_NAME: &str = "Solis";
pub const ECOSYSTEM_VERSION: &str = env!("CARGO_PKG_VERSION");
