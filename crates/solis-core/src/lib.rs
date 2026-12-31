//! Solis Core — shared, application-agnostic foundation for the Solis ecosystem.
//!
//! Design goals: zero background threads unless explicitly requested, bounded memory,
//! offline-only behaviour, and small compile-time footprint (no async runtime required).

pub mod autosave;
pub mod error;
pub mod jobs;
pub mod paths;
pub mod recent;
pub mod settings;
pub mod shortcuts;
pub mod undo;
pub mod units;

pub use error::{Result, SolisError};

/// Ecosystem version, surfaced in every application's About panel.
pub const ECOSYSTEM_NAME: &str = "Solis";
pub const ECOSYSTEM_VERSION: &str = env!("CARGO_PKG_VERSION");
