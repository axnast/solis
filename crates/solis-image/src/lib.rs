//! Solis Image Engine — bounded-memory, tile-oriented raster imaging.
//!
//! Core representation: [`Surface`], a straight-alpha RGBA8 buffer with optional
//! tiling metadata. All heavy operations (filters, resizes, adjustments) process in
//! bounded stripes/tiles and accept a [`solis_core::jobs::Progress`] token so the UI can
//! cancel long work. Nothing here spawns threads unless explicitly using rayon's scoped
//! pool through `par_*` helpers.

pub mod adjust;
pub mod blend;
pub mod brush;
pub mod codec;
pub mod exif;
pub mod filter;
pub mod hdr;
pub mod ops;
pub mod paint;
pub mod psd;
pub mod raw;
pub mod selection;
pub mod surface;
pub mod tile;

pub use surface::Surface;
pub use tile::TiledImage;
pub use selection::Selection;
