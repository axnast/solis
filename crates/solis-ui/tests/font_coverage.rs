//! Guards that the UI only uses characters the bundled fonts can draw.
//!
//! egui ships a small set of fonts (Hack, Ubuntu-Light, NotoEmoji). Any character
//! outside them renders as a tofu box — the exact defect that made every Canvas
//! and Vector tool button an empty square, while every document-level test still
//! passed because nothing looks at pixels or fonts.
//!
//! This test scans the UI source for non-ASCII characters inside string literals
//! and asks egui whether it can render each one. It is deliberately a source
//! scan rather than a pixel check: it catches the mistake as soon as it is typed,
//! and it names the file and line so the fix is obvious.

use egui::FontId;

/// Files that draw UI text. Paths are relative to the workspace root.
const SCAN_DIRS: [&str; 4] = [
    "apps/solis-canvas/src",
    "apps/solis-vector/src",
    "apps/solis-darkroom/src",
    "crates/solis-ui/src",
];

fn workspace_root() -> std::path::PathBuf {
    // The test binary runs with the crate directory as its working directory.
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/ has no parent")
        .parent()
        .expect("workspace root vanished")
        .to_path_buf()
}

/// Extract the characters that sit inside `"…"` string literals on one line.
///
/// A full parser is unnecessary: this looks for quotes that are not escaped,
/// which covers ordinary UI strings while ignoring character literals such as
/// `'"'` because those open and close on the same character.
fn chars_in_string_literals(line: &str) -> Vec<char> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    let mut in_string = false;
    let mut prev_backslash = false;
    while let Some(c) = chars.next() {
        match c {
            '"' if !prev_backslash => in_string = !in_string,
            _ if in_string => out.push(c),
            _ => {}
        }
        prev_backslash = c == '\\' && !prev_backslash;
    }
    out
}

/// Collect every (file, line, char) triple that draws a non-ASCII character.
fn non_ascii_ui_chars() -> Vec<(String, usize, char)> {
    let root = workspace_root();
    let mut hits = Vec::new();
    for dir in SCAN_DIRS {
        let path = root.join(dir);
        let entries = match std::fs::read_dir(&path) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let file = entry.path();
            if file.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            for (i, line) in text.lines().enumerate() {
                // Skip comments: they are not drawn, and doc comments use prose
                // dashes that would otherwise create noise.
                let trimmed = line.trim_start();
                if trimmed.starts_with("//") {
                    continue;
                }
                for c in chars_in_string_literals(line) {
                    if !c.is_ascii() {
                        hits.push((
                            format!("{dir}/{}", file.file_name().unwrap().to_string_lossy()),
                            i + 1,
                            c,
                        ));
                    }
                }
            }
        }
    }
    hits
}

#[test]
fn ui_source_scans_at_least_something() {
    // If the paths above are wrong this test silently checks nothing, so assert
    // that the scan is actually reading the apps.
    let root = workspace_root();
    for dir in SCAN_DIRS {
        assert!(
            root.join(dir).is_dir(),
            "scan directory {dir} does not exist from {}",
            root.display()
        );
    }
}

#[test]
fn every_ui_character_has_a_glyph_in_the_bundled_fonts() {
    let ctx = egui::Context::default();
    let hits = non_ascii_ui_chars();
    assert!(
        !hits.is_empty(),
        "the scan found no UI strings at all, so it is not testing anything"
    );

    // UI labels use the proportional family. Checking *any* family is wrong: the
    // monospace face (Hack) contains box-drawing symbols like U+25B8 that the
    // proportional face (Ubuntu-Light) does not, which is exactly how the
    // "Catalog ▸ Import folder" label ended up as a tofu box.
    let font_ids = [FontId::proportional(12.0), FontId::proportional(16.0)];
    let missing: Vec<String> = ctx.fonts_mut(|fonts| {
        hits.iter()
            .filter(|(_, _, c)| !font_ids.iter().any(|f| fonts.has_glyph(f, *c)))
            .map(|(file, line, c)| format!("{file}:{line}: U+{:04X} {c:?}", *c as u32))
            .collect()
    });

    assert!(
        missing.is_empty(),
        "{} UI character(s) would render as an empty box because no bundled font \
         contains them:\n{}",
        missing.len(),
        missing.join("\n")
    );
}
