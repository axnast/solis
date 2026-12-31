//! Solis Typography — font database, shaping, layout, and rasterization.
//!
//! Uses `fontdb` for discovery of locally installed fonts (no downloads: fully offline),
//! `rustybuzz` for OpenType shaping (ligatures, kerning, complex scripts) and `ab_glyph`
//! for glyph rasterization into coverage masks.

pub mod database;
pub mod layout;
pub mod path_text;
pub mod raster;
pub mod render;

pub use database::{FontDatabase, FontFace};
pub use layout::{TextAlign, TextLayout, TextRun, TextStyle};
pub use raster::{GlyphCache, GlyphMask};
