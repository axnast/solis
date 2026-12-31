//! Text extraction and search across PDF pages.

use solis_core::Result;
use std::path::Path;

/// Extract the text layer of the whole document (or selected 1-based pages).
pub fn extract_text(path: &Path, pages: Option<&[u32]>) -> Result<String> {
    let doc = super::load_document(path)?;
    match pages {
        Some(p) => doc.extract_text(p).map_err(super::map_lopdf),
        None => {
            let all: Vec<u32> = doc.get_pages().keys().copied().collect();
            doc.extract_text(&all).map_err(super::map_lopdf)
        }
    }
}

/// A search hit with 1-based page number and byte offset inside that page's text.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub page: u32,
    pub offset: usize,
    pub context: String,
}

/// Case-insensitive text search returning up to `max_hits` matches.
pub fn search_text(path: &Path, query: &str, max_hits: usize) -> Result<Vec<SearchHit>> {
    let doc = super::load_document(path)?;
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    let needle = query.to_lowercase();
    let mut hits = Vec::new();
    if needle.is_empty() {
        return Ok(hits);
    }
    for p in pages {
        let Ok(text) = doc.extract_text(&[p]) else {
            continue;
        };
        let hay = text.to_lowercase();
        let mut start = 0;
        while let Some(pos) = hay[start..].find(&needle) {
            let abs = start + pos;
            let ctx_start = text[..abs]
                .char_indices()
                .rev()
                .nth(30)
                .map(|(i, _)| i)
                .unwrap_or(0);
            let ctx_end = text[abs..]
                .char_indices()
                .nth(60)
                .map(|(i, _)| abs + i)
                .unwrap_or(text.len());
            hits.push(SearchHit {
                page: p,
                offset: abs,
                context: text[ctx_start..ctx_end].replace('\n', " "),
            });
            if hits.len() >= max_hits {
                return Ok(hits);
            }
            start = abs + needle.len();
            if start >= hay.len() {
                break;
            }
        }
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::{PdfBuilder, PdfFont};

    #[test]
    fn extract_and_search() {
        let mut b = PdfBuilder::new(300.0, 200.0);
        b.text(10.0, 100.0, 12.0, PdfFont::Helvetica, "The quick brown fox");
        b.new_page(300.0, 200.0);
        b.text(
            10.0,
            100.0,
            12.0,
            PdfFont::Helvetica,
            "jumps over the lazy dog",
        );
        let dir = std::env::temp_dir().join(format!("solis-pdf-text-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("s.pdf");
        std::fs::write(&p, b.finish()).unwrap();
        let text = extract_text(&p, None).unwrap();
        assert!(text.contains("quick"), "text={text}");
        let hits = search_text(&p, "LAZY", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
