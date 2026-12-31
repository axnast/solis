//! Offline font database backed by `fontdb` (system fonts + user-supplied files).

use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct FontDatabase {
    db: fontdb::Database,
}

#[derive(Debug, Clone)]
pub struct FontFace {
    pub id: fontdb::ID,
    pub family: String,
    pub style: String,
    pub weight: u16,
}

impl FontDatabase {
    /// Load system fonts only (lazy in-memory index; no network access).
    pub fn load_system() -> Self {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Self { db }
    }

    pub fn empty() -> Self {
        Self {
            db: fontdb::Database::new(),
        }
    }

    /// Load a font file from disk (TTF/OTF/TTC). Returns false on parse failure.
    pub fn load_file(&mut self, path: &Path) -> bool {
        let before = self.db.len();
        self.db.load_font_file(path).is_ok() && self.db.len() > before
    }

    pub fn load_dir(&mut self, dir: &Path) {
        self.db.load_fonts_dir(dir);
    }

    pub fn families(&self) -> Vec<String> {
        let mut families: Vec<String> = self
            .db
            .faces()
            .map(|f| {
                f.families
                    .first()
                    .map(|(name, _)| name.clone())
                    .unwrap_or_else(|| "Unnamed".to_string())
            })
            .collect();
        families.sort();
        families.dedup();
        families
    }

    pub fn faces(&self) -> Vec<FontFace> {
        self.db
            .faces()
            .map(|f| FontFace {
                id: f.id,
                family: f
                    .families
                    .first()
                    .map(|(n, _)| n.clone())
                    .unwrap_or_default(),
                style: format!("{:?}", f.style),
                weight: f.weight.0,
            })
            .collect()
    }

    pub fn query(&self, family: &str, bold: bool, italic: bool) -> Option<fontdb::ID> {
        let weight = if bold {
            fontdb::Weight::BOLD
        } else {
            fontdb::Weight::NORMAL
        };
        let style = if italic {
            fontdb::Style::Italic
        } else {
            fontdb::Style::Normal
        };
        self.db
            .query(&fontdb::Query {
                families: &[fontdb::Family::Name(family)],
                weight,
                stretch: fontdb::Stretch::Normal,
                style,
            })
            .or_else(|| {
                self.db.query(&fontdb::Query {
                    families: &[fontdb::Family::SansSerif],
                    weight,
                    stretch: fontdb::Stretch::Normal,
                    style,
                })
            })
    }

    /// Load the raw font bytes for a face (kept in memory by fontdb).
    pub fn with_face_data<T>(&self, id: fontdb::ID, f: impl FnOnce(&[u8], u32) -> T) -> Option<T> {
        self.db.with_face_data(id, f)
    }

    /// Font file paths known to the database (for the font browser panel).
    pub fn sources(&self) -> Vec<PathBuf> {
        self.db
            .faces()
            .filter_map(|f| match &f.source {
                fontdb::Source::File(p) => Some(p.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        self.db.len()
    }

    pub fn is_empty(&self) -> bool {
        self.db.len() == 0
    }

    pub fn inner(&self) -> &fontdb::Database {
        &self.db
    }
}

impl Default for FontDatabase {
    fn default() -> Self {
        Self::load_system()
    }
}

/// A single embedded fallback font so that Solis is usable on a machine with no fonts.
pub fn embedded_fallback() -> Option<Arc<Vec<u8>>> {
    // Solis ships no third-party font binaries by default (licensing audit, see
    // docs/LICENSES.md); we fall back to the system sans-serif face instead.
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_fonts_available_on_dev_machine() {
        let db = FontDatabase::load_system();
        // Cannot assert a count (CI may have no fonts) but must not panic.
        let _ = db.families();
        let _ = db.len();
    }
}
