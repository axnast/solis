//! Offline help entries and the honest "Known limitations" list.

use solis_ui::help::HelpEntry;

/// Help topics shown in Help > User Guide (F2).
pub fn help_entries() -> Vec<HelpEntry> {
    let mut entries = vec![
        HelpEntry::new(
            "What Solis Darkroom is",
            "Solis Darkroom is a non-destructive photo catalog and RAW developer. It imports photos by reference \
             (the originals are never modified), stores ratings, flags, labels, keywords and a develop-settings blob \
             per photo in a JSON catalog, and renders proofs from those settings on demand. Everything runs offline.",
        ),
        HelpEntry::new(
            "Importing photos",
            "File > Import folder… scans a folder recursively for supported images and camera RAW files. Files already \
             in the catalog are skipped by path (case-insensitive), including duplicates inside the same batch. \
             You can also drop files or folders onto the window. Removing a photo from the catalog never deletes the file.",
        )
        .with_shortcut("Ctrl+I"),
        HelpEntry::new(
            "The catalog",
            "The catalog is saved as catalog.json in the Solis Darkroom config folder. Use File > Save catalog \
             (Ctrl+S) to write it immediately. Photo records whose file has disappeared are kept and flagged as \
             missing by File > Check missing files; nothing is removed automatically.",
        ),
        HelpEntry::new(
            "Library: rating, flags and labels",
            "0-5 sets the star rating of the selected photo(s), P toggles Pick, X toggles Reject, and 6-9 cycle the \
             colour label. Ratings and flags are written into the catalog, not into the image file.",
        )
        .with_shortcut("0-5 · P · X"),
        HelpEntry::new(
            "Selecting and navigating",
            "Arrow keys move through the visible photos. Shift+arrow extends the selection, Ctrl+click toggles one \
             photo, Shift+click selects a range, and Ctrl+A selects everything currently visible. Batch actions \
             (rating, flags, sync, export) apply to the whole selection.",
        )
        .with_shortcut("Arrows · Shift · Ctrl"),
        HelpEntry::new(
            "Develop module (non-destructive)",
            "Every slider in the right-hand panel edits the DevelopSettings blob of the selected photo. Nothing is \
             rendered into the original: proofs and exports re-apply the settings each time. Sections cover Light \
             (exposure, contrast, highlights/shadows, whites/blacks, white balance, vibrance/saturation, clarity, \
             dehaze, hue), Tone curve, Colour (split toning and 8-band HSL), Detail (sharpening and noise reduction), \
             Effects (vignette, grain) and Geometry (crop and straighten).",
        ),
        HelpEntry::new(
            "Presets",
            "The Presets section lists built-in looks (Punchy, Matte, B&W, Portrait warm, Landscape, Golden hour, \
             Cool night, High key, Square crop) and your own presets. 'Save as user preset…' writes a JSON file into \
             the presets folder in the config directory; user presets can be deleted, built-ins cannot.",
        ),
        HelpEntry::new(
            "Before / after and zoom",
            "Press Backslash or the Before/After button to compare the developed proof with the untouched original. \
             Split view shows the original on the left half and the developed image on the right. The mouse wheel \
             zooms the canvas, Ctrl+0 fits, Ctrl+1 shows 100%.",
        )
        .with_shortcut("\\ · Ctrl+0 · Ctrl+1"),
        HelpEntry::new(
            "Copy, paste and sync settings",
            "Ctrl+Shift+C copies the develop settings of the current photo into the app clipboard; Ctrl+Shift+V pastes \
             them into every selected photo. Edit > Sync settings to selection copies from the current photo to the \
             rest of the selection and leaves the current photo unchanged.",
        ),
        HelpEntry::new(
            "Virtual copies",
            "Edit > Create virtual copy makes a second catalog record that points at the same file but has its own \
             independent develop settings, rating, flags and keywords.",
        ),
        HelpEntry::new(
            "Proofs and the preview budget",
            "Proofs are built on a background thread so the interface never waits on a decode. They are cached by \
             (photo id, settings hash, requested size) and evicted least-recently-used once the cache byte budget is \
             reached. Preferences > Proof long edge controls the long edge of canvas proofs and the cache size.",
        ),
        HelpEntry::new(
            "Exporting",
            "File > Export… renders the selected photos (or all visible photos) at full resolution with develop \
             settings applied, to JPEG, PNG or TIFF. You can limit the longest edge, set JPEG quality, choose a file \
             name pattern using {name}, {index} and {rating}, and let existing files be overwritten or auto-numbered. \
             Export runs in the background with progress in the status bar.",
        )
        .with_shortcut("Ctrl+Shift+E"),
        HelpEntry::new(
            "Camera RAW",
            "DNG, CR2, CR3, NEF, ARW, RAF, ORF, RW2, PEF, SRW, 3FR, IIQ and X3F files are decoded by the shared RAW \
             path (bilinear demosaic, as-shot white balance, filmic shoulder) and then edited as usual. RAW files do \
             not carry EXIF into the catalog beyond camera name and dimensions.",
        ),
        HelpEntry::new(
            "Offline and private",
            "Solis Darkroom never contacts the network. There are no accounts, no cloud sync, no telemetry and no \
             update checks. Catalog, presets and preferences are plain JSON files on this computer.",
        ),
    ];
    entries.extend(solis_ui::help::common_entries("Solis Darkroom"));
    entries
}

/// The "Known limitations" window content. Each entry is a title and an honest
/// explanation of what the app does *not* do.
pub fn limitations() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "Bilinear RAW demosaic only",
            "RAW files are demosaiced with the shared bilinear filter, not a adaptive or machine-learned demosaicer. \
             High-ISO RAW files show more colour moiré and zippering than a dedicated converter. Floating-point RAW \
             layouts and non-Bayer sensors are rejected with an error.",
        ),
        (
            "No colour management (ICC / CMYK)",
            "Everything is processed and exported in sRGB 8-bit. Embedded ICC profiles are ignored, there is no \
             soft-proofing, no Adobe RGB / Display P3 output and no CMYK or printer export.",
        ),
        (
            "No panorama, HDR merge or stacking",
            "There is no panorama stitching, no HDR merge from exposure brackets, no focus stacking and no \
             super-resolution. Each photo is developed on its own.",
        ),
        (
            "No face or subject recognition",
            "There is no face detection, no people view, no subject/sky masking and no AI denoise or AI upscaling. \
             Keywords are manual.",
        ),
        (
            "No cloud sync, no plugins, no mobile",
            "The catalog lives only on this computer. There is no Creative Cloud-style sync, no shared catalogs, no \
             plugin SDK and no mobile or web companion.",
        ),
        (
            "No GPU denoise or GPU processing",
            "Develop passes and proofs run on the CPU in the shared imaging engine. The GPU is only used to display \
             the finished proof texture.",
        ),
        (
            "Simple noise reduction and sharpening",
            "Luminance noise reduction is a median filter (plus a light blur at high strengths), not a wavelet or \
             learned denoiser. Sharpening uses a single unsharp-mask pass; the Detail and Masking sliders are stored \
             in the catalog but do not change the result.",
        ),
        (
            "Straighten extends edge pixels",
            "Rotating with the Straighten slider samples the crop area without inventing new pixels, so edges clamp \
             to the nearest source pixel. Use Crop after straightening to trim the edges.",
        ),
        (
            "RAW edits are applied in sRGB, not linear RAW",
            "The RAW file is first developed with its base exposure and white balance into an 8-bit sRGB image; the \
             Darkroom sliders then operate on that. White balance and exposure recovery on severely clipped RAW \
             highlights is therefore more limited than a converter that keeps the edit stack in linear RAW space.",
        ),
        (
            "EXIF metadata is read-only and partial",
            "Capture metadata is read from EXIF for raster files (camera, lens, ISO, shutter, aperture, focal length, \
             date) and only camera/dimensions for RAW. Ratings, flags and keywords are stored in the catalog only and \
             are never written back into JPEG/TIFF/XMP sidecars.",
        ),
        (
            "Export is 8-bit only",
            "JPEG, PNG and TIFF export is 8-bit per channel. 16-bit TIFF, JPEG XL, AVIF, PSD and DNG output are not \
             offered.",
        ),
        (
            "Catalog is single-user and flat",
            "The catalog is one JSON file loaded into memory. There are no collections, smart collections, stacks \
             (beyond virtual copies), print or book modules, slideshows or web galleries.",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_entries_are_non_empty_and_searchable() {
        let entries = help_entries();
        assert!(
            entries.len() >= 12,
            "expected a useful number of help topics, got {}",
            entries.len()
        );
        for e in &entries {
            assert!(!e.title.is_empty());
            assert!(e.body.len() > 20, "topic '{}' has too little text", e.title);
        }
        let hits = solis_ui::help::search_entries(&entries, "preset");
        assert!(!hits.is_empty(), "search for 'preset' must find a topic");
        assert!(entries.iter().any(|e| e.title.contains("non-destructive")));
        assert!(entries
            .iter()
            .any(|e| e.title.contains("Known") || e.body.contains("never modified")));
    }

    #[test]
    fn limitations_are_honest_and_cover_required_topics() {
        let lims = limitations();
        assert!(lims.len() >= 8);
        let all: String = lims
            .iter()
            .map(|(t, b)| format!("{t} {b}"))
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        for needle in [
            "bilinear", "icc", "cmyk", "panorama", "hdr", "face", "cloud", "gpu", "denoise",
        ] {
            assert!(all.contains(needle), "limitations must mention '{needle}'");
        }
        for (t, b) in &lims {
            assert!(
                !t.is_empty() && b.len() > 30,
                "limitation '{t}' needs a real explanation"
            );
        }
    }
}
