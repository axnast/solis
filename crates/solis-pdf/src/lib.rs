//! Solis PDF Engine — pure-Rust PDF rasterization (`hayro`), reading/editing (`lopdf`)
//! and a small content builder for generating documents from Solis layouts.

pub mod build;
pub mod edit;
pub mod render;
pub mod text;

pub use build::{PdfBuilder, PdfFont, PdfImage};
pub use render::{page_count, page_sizes, render_page, render_page_to_surface};

use solis_core::{Result, SolisError};
use std::path::Path;

pub fn map_lopdf(e: lopdf::Error) -> SolisError {
    SolisError::invalid(format!("pdf: {e}"))
}

pub fn load_document(path: &Path) -> Result<lopdf::Document> {
    lopdf::Document::load(path).map_err(map_lopdf)
}
