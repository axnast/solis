//! Document-level PDF editing: merge, split, rotate, delete/insert pages, metadata.

use lopdf::{Document, Object, ObjectId};
use solis_core::{Result, SolisError};
use std::collections::BTreeMap;
use std::path::Path;

fn save_doc(doc: &mut Document, out: &Path) -> Result<()> {
    doc.save(out)
        .map(|_| ())
        .map_err(|e| SolisError::other(format!("pdf save failed: {e}")))
}

/// Merge several PDFs in order into one document. Returns the page count.
///
/// Each source document is renumbered, its pages re-parented under a fresh page tree,
/// and its remaining (non-Catalog/Pages/Page/Outlines) objects copied over.
pub fn merge_files(inputs: &[&Path], out: &Path) -> Result<usize> {
    if inputs.is_empty() {
        return Err(SolisError::invalid("merge needs at least one input"));
    }
    let mut merged = Document::with_version("1.5");
    let mut max_id: u32 = 1;
    let mut pages: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut catalog: Option<ObjectId> = None;
    let mut pages_root: Option<ObjectId> = None;

    for path in inputs {
        let mut doc = Document::load(path).map_err(super::map_lopdf)?;
        // Resolve inherited page attributes before renumbering.
        for page_id in doc.get_pages().into_values() {
            if let Ok(dict) = doc.get_object(page_id).and_then(|o| o.as_dict()).cloned() {
                doc.objects.insert(page_id, Object::Dictionary(dict));
            }
        }
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;
        for page_id in doc.get_pages().into_values() {
            if let Ok(obj) = doc.get_object(page_id) {
                pages.insert(page_id, obj.clone());
            }
        }
        for (id, obj) in doc.objects {
            match obj.type_name().unwrap_or(b"") {
                b"Catalog" => {
                    if catalog.is_none() {
                        catalog = Some(id);
                    }
                }
                b"Pages" => {
                    if pages_root.is_none() {
                        pages_root = Some(id);
                    }
                }
                b"Page" | b"Outlines" | b"Outline" => {}
                _ => {
                    objects.insert(id, obj);
                }
            }
        }
    }

    let catalog_id = catalog.ok_or_else(|| SolisError::invalid("merged input has no catalog"))?;
    let pages_id =
        pages_root.ok_or_else(|| SolisError::invalid("merged input has no pages tree"))?;

    for (id, obj) in objects {
        merged.objects.insert(id, obj);
    }
    for (id, obj) in &pages {
        let mut dict = obj.as_dict().map_err(super::map_lopdf)?.clone();
        dict.set("Parent", pages_id);
        merged.objects.insert(*id, Object::Dictionary(dict));
    }
    let kids: Vec<Object> = pages.keys().map(|id| Object::Reference(*id)).collect();
    let mut pages_dict = lopdf::Dictionary::new();
    pages_dict.set("Type", "Pages");
    pages_dict.set("Kids", kids);
    pages_dict.set("Count", pages.len() as i64);
    merged
        .objects
        .insert(pages_id, Object::Dictionary(pages_dict));

    let mut cat = merged
        .objects
        .get(&catalog_id)
        .and_then(|o| o.as_dict().ok())
        .cloned()
        .unwrap_or_default();
    cat.set("Pages", pages_id);
    cat.remove(b"Outlines");
    merged.objects.insert(catalog_id, Object::Dictionary(cat));
    merged.trailer.set("Root", catalog_id);
    merged.max_id = max_id;
    merged.renumber_objects();

    save_doc(&mut merged, out)?;
    Ok(pages.len())
}

/// Extract pages (1-based, in the given order) into a new document.
pub fn extract_pages(src: &Path, pages: &[u32], out: &Path) -> Result<usize> {
    let mut doc = Document::load(src).map_err(super::map_lopdf)?;
    let total = doc.get_pages().len() as u32;
    let keep: Vec<u32> = pages
        .iter()
        .copied()
        .filter(|p| *p >= 1 && *p <= total)
        .collect();
    if keep.is_empty() {
        return Err(SolisError::invalid("no valid pages selected"));
    }
    let remove: Vec<u32> = (1..=total).filter(|p| !keep.contains(p)).collect();
    if !remove.is_empty() {
        doc.delete_pages(&remove);
    }
    save_doc(&mut doc, out)?;
    Ok(keep.len())
}

/// Rotate all pages by `degrees` (multiple of 90, clockwise).
pub fn rotate_all(src: &Path, degrees: i64, out: &Path) -> Result<()> {
    if degrees % 90 != 0 {
        return Err(SolisError::invalid("rotation must be a multiple of 90"));
    }
    let mut doc = Document::load(src).map_err(super::map_lopdf)?;
    for (_, page_id) in doc.get_pages() {
        if let Ok(dict) = doc.get_object_mut(page_id).and_then(|o| o.as_dict_mut()) {
            let current = dict.get(b"Rotate").and_then(|o| o.as_i64()).unwrap_or(0);
            dict.set("Rotate", (current + degrees).rem_euclid(360));
        }
    }
    save_doc(&mut doc, out)?;
    Ok(())
}

/// Delete pages (1-based).
pub fn delete_pages(src: &Path, pages: &[u32], out: &Path) -> Result<usize> {
    let mut doc = Document::load(src).map_err(super::map_lopdf)?;
    let total = doc.get_pages().len();
    let valid: Vec<u32> = pages
        .iter()
        .copied()
        .filter(|p| *p >= 1 && *p as usize <= total)
        .collect();
    if valid.len() >= total {
        return Err(SolisError::invalid("cannot delete every page"));
    }
    doc.delete_pages(&valid);
    save_doc(&mut doc, out)?;
    Ok(total - valid.len())
}

/// Compress streams and prune unused objects.
pub fn optimize(src: &Path, out: &Path) -> Result<(u64, u64)> {
    let before = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let mut doc = Document::load(src).map_err(super::map_lopdf)?;
    doc.compress();
    doc.prune_objects();
    save_doc(&mut doc, out)?;
    let after = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    Ok((before, after))
}

/// Replace document metadata fields.
pub fn set_metadata(
    src: &Path,
    out: &Path,
    title: Option<&str>,
    author: Option<&str>,
    subject: Option<&str>,
) -> Result<()> {
    let mut doc = Document::load(src).map_err(super::map_lopdf)?;
    let info_id = match doc.trailer.get(b"Info").and_then(|o| o.as_reference()) {
        Ok(id) => id,
        Err(_) => {
            let id = doc.add_object(lopdf::Dictionary::new());
            doc.trailer.set("Info", id);
            id
        }
    };
    if let Ok(dict) = doc.get_object_mut(info_id).and_then(|o| o.as_dict_mut()) {
        if let Some(t) = title {
            dict.set("Title", Object::string_literal(t));
        }
        if let Some(a) = author {
            dict.set("Author", Object::string_literal(a));
        }
        if let Some(s) = subject {
            dict.set("Subject", Object::string_literal(s));
        }
        dict.set("Producer", Object::string_literal("Solis PDF Engine"));
    }
    save_doc(&mut doc, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::{PdfBuilder, PdfFont};

    fn make_pdf(path: &Path, pages: usize, label: &str) {
        let mut b = PdfBuilder::new(200.0, 200.0);
        for i in 0..pages {
            if i > 0 {
                b.new_page(200.0, 200.0);
            }
            b.text(
                10.0,
                100.0,
                12.0,
                PdfFont::Helvetica,
                &format!("{label} page {i}"),
            );
        }
        std::fs::write(path, b.finish()).unwrap();
    }

    #[test]
    fn merge_split_rotate_roundtrip() {
        let dir = std::env::temp_dir().join(format!("solis-pdf-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.pdf");
        let b = dir.join("b.pdf");
        let m = dir.join("m.pdf");
        make_pdf(&a, 2, "A");
        make_pdf(&b, 1, "B");
        let n = merge_files(&[&a, &b], &m).unwrap();
        assert_eq!(n, 3);
        let merged = Document::load(&m).unwrap();
        assert_eq!(merged.get_pages().len(), 3);
        let text = merged.extract_text(&[3]).unwrap();
        assert!(text.contains("B page 0"), "text={text}");
        let e = dir.join("e.pdf");
        assert_eq!(extract_pages(&m, &[3, 1], &e).unwrap(), 2);
        let r = dir.join("r.pdf");
        rotate_all(&e, 90, &r).unwrap();
        let doc = Document::load(&r).unwrap();
        for (_, pid) in doc.get_pages() {
            let rot = doc
                .get_object(pid)
                .unwrap()
                .as_dict()
                .unwrap()
                .get(b"Rotate")
                .and_then(|o| o.as_i64())
                .unwrap();
            assert_eq!(rot, 90);
        }
        let d = dir.join("d.pdf");
        assert_eq!(delete_pages(&m, &[2], &d).unwrap(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
