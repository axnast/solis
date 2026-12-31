//! Non-UI application state for Solis Canvas: host wiring, preferences, presets,
//! recent-file lists and the canvas interaction state machine.
//!
//! Keeping this separate from `ui.rs` means the document + editing behaviour can be
//! unit-tested without an egui context.

use crate::doc::Document;
use crate::tools::{BrushSettings, GradientSettings, SelectMode, Tool};
use solis_ui::project::{AppSettingsLite, BackgroundJob, ProjectHost};

pub const APP_NAME: &str = "Solis Canvas";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DOC_EXT: &str = "soliscanvas";

/// How the application should react to a dropped file or a recent-file click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingOpen {
    None,
    Path(String),
}

/// Canvas-level preferences stored inside the project settings `extra` blob.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Prefs {
    /// Max pixels composited for the on-screen proof (0 = full resolution).
    pub preview_pixels: u64,
    /// Autosave interval in minutes (0 disables).
    pub autosave_minutes: u32,
    /// Undo history depth.
    pub undo_depth: u32,
    /// Snap shapes/text to a 1px grid while dragging.
    pub snap_grid: bool,
    /// Show the checkerboard behind transparent pixels.
    pub checkerboard: bool,
    /// Show the rulers on the canvas edges.
    pub rulers: bool,
    /// Show the brush cursor circle.
    pub brush_cursor: bool,
    /// Selection tolerance for the magic wand (0..1).
    pub wand_tolerance: f32,
    /// Feather radius applied to new selections (px).
    pub feather: u32,
    /// Default JPEG/WebP export quality (1..100).
    pub export_quality: u8,
    /// Path to the user's brushes JSON file.
    pub brushes_file: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            preview_pixels: 4_000_000,
            autosave_minutes: 1,
            undo_depth: 48,
            snap_grid: false,
            checkerboard: true,
            rulers: true,
            brush_cursor: true,
            wand_tolerance: 0.12,
            feather: 0,
            export_quality: 92,
            brushes_file: String::new(),
        }
    }
}

impl Prefs {
    pub fn from_settings(s: &AppSettingsLite) -> Self {
        serde_json::from_value(s.extra.clone()).unwrap_or_default()
    }
    pub fn write_into(&self, s: &mut AppSettingsLite) {
        s.extra = serde_json::to_value(self).unwrap_or(serde_json::Value::Null);
    }
}

/// Named filter preset shown in the Filter Gallery.
#[derive(Debug, Clone, Copy)]
pub struct FilterPreset {
    pub name: &'static str,
    pub kind: crate::ops::FilterKind,
    pub amount: f32,
}

pub fn filter_presets() -> Vec<FilterPreset> {
    use crate::ops::FilterKind::*;
    vec![
        FilterPreset {
            name: "Soft focus",
            kind: GaussianBlur,
            amount: 2.5,
        },
        FilterPreset {
            name: "Dream glow",
            kind: UnsharpMask,
            amount: 0.6,
        },
        FilterPreset {
            name: "Crisp detail",
            kind: Sharpen,
            amount: 1.6,
        },
        FilterPreset {
            name: "Film grain",
            kind: AddNoise,
            amount: 9.0,
        },
        FilterPreset {
            name: "Newsprint",
            kind: Posterize,
            amount: 4.0,
        },
        FilterPreset {
            name: "High contrast line art",
            kind: FindEdges,
            amount: 1.0,
        },
        FilterPreset {
            name: "Mosaic",
            kind: Pixelate,
            amount: 14.0,
        },
        FilterPreset {
            name: "Noir",
            kind: Grayscale,
            amount: 1.0,
        },
        FilterPreset {
            name: "Vintage",
            kind: Sepia,
            amount: 1.0,
        },
        FilterPreset {
            name: "Lens vignette",
            kind: Vignette,
            amount: 45.0,
        },
        FilterPreset {
            name: "Stamped metal",
            kind: Emboss,
            amount: 1.0,
        },
    ]
}

/// Canvas interaction state that is not part of the document.
pub struct CanvasState {
    pub tool: Tool,
    pub select_mode: SelectMode,
    pub brush: BrushSettings,
    pub gradient: GradientSettings,
    pub gesture: crate::tools::Gesture,
    /// Clone-stamp source offset relative to the current stroke position.
    pub clone_offset: Option<solis_geom::Point>,
    /// Current pointer position in document coordinates (if over the canvas).
    pub cursor_doc: Option<solis_geom::Point>,
    /// When the pointer left the canvas.
    pub cursor_left: bool,
    /// Stroke seed increments every stroke so scatter/jitter vary.
    pub stroke_seed: u32,
    /// Last stroke pressure (pen support via egui `PointerButton` pressure is not
    /// exposed; mouse always uses 1.0, this is the user-adjustable fallback).
    pub pressure: f32,
    /// Shape options.
    pub shape_fill: bool,
    pub shape_stroke: bool,
    pub shape_stroke_width: f32,
    /// Text options.
    pub text_style: solis_text::TextStyle,
    /// Polygon lasso in-progress points (double-click / Enter closes).
    pub poly_points: Vec<solis_geom::Point>,
    /// Show the "fit on next frame" flag.
    pub fit_pending: bool,
    /// Revision counter bumped on every document mutation (drives compositing cache).
    pub revision: u64,
    /// Last time the composite cache was rebuilt.
    pub last_composite_ms: u64,
    /// Cached composited proof for the current revision/scale.
    pub proof: Option<(u64, f32, solis_image::Surface)>,
    /// Last exported/imported message for the status bar.
    pub notice: Option<(String, bool)>,
    pub notice_until_ms: u64,
    /// Active background export/import job.
    pub job: Option<(String, BackgroundJob<String>)>,
    /// Path of a file dropped onto the window, if any.
    pub dropped_file: Option<String>,
    /// When true, the next composite rebuild uses the full resolution.
    pub full_quality: bool,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            tool: Tool::Brush,
            select_mode: SelectMode::Replace,
            brush: BrushSettings::default(),
            gradient: GradientSettings::default(),
            gesture: crate::tools::Gesture::None,
            clone_offset: None,
            cursor_doc: None,
            cursor_left: true,
            stroke_seed: 1,
            pressure: 1.0,
            shape_fill: true,
            shape_stroke: false,
            shape_stroke_width: 4.0,
            text_style: solis_text::TextStyle::default(),
            poly_points: Vec::new(),
            fit_pending: true,
            revision: 1,
            last_composite_ms: 0,
            proof: None,
            notice: None,
            notice_until_ms: 0,
            job: None,
            dropped_file: None,
            full_quality: false,
        }
    }
}

impl CanvasState {
    /// Mark the document as changed so the proof is rebuilt.
    pub fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Set a transient status-bar notice (success = green).
    pub fn notify(&mut self, msg: impl Into<String>, ok: bool) {
        self.notice = Some((msg.into(), ok));
        self.notice_until_ms = now_ms() + 6000;
    }

    /// The current notice while it is still within its display window.
    pub fn notice_visible(&self) -> Option<&(String, bool)> {
        if now_ms() < self.notice_until_ms {
            self.notice.as_ref()
        } else {
            None
        }
    }
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Format a duration in milliseconds for the status bar.
pub fn format_ms(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.2} s", ms as f64 / 1000.0)
    }
}

/// Return the byte size of the document's pixel data (for undo accounting).
pub fn document_bytes(doc: &Document) -> usize {
    let mut total = 0usize;
    for l in &doc.layers {
        total += l.bytes();
    }
    total + doc.width as usize * doc.height as usize
}

/// Human-readable list of recent files, newest first.
pub fn recent_labels(host: &ProjectHost<Document>) -> Vec<(String, String)> {
    host.recent
        .iter()
        .rev()
        .take(12)
        .map(|p| {
            let name = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            (name, p.to_string_lossy().to_string())
        })
        .collect()
}

/// Build the default help entries for the editor.
pub fn help_entries() -> Vec<solis_ui::help::HelpEntry> {
    use solis_ui::help::HelpEntry;
    let mut v = solis_ui::help::common_entries(APP_NAME);
    v.extend([
        HelpEntry::new(
            "Painting and retouching",
            "B Brush · E Eraser · S Clone Stamp (Alt+click to set the source) · J Spot Healing · \
             G Gradient · K Paint Bucket. Brush size with [ and ], hardness with Shift+[ / Shift+]. \
             The options bar shows the active brush settings; the Brushes panel lists built-in and \
             user presets. Painting is clipped to the active selection and respects the layer mask.",
        )
        .with_shortcut("B / E / S / J / G / K"),
        HelpEntry::new(
            "Selections",
            "M Rectangular Marquee · Shift+M Elliptical Marquee · L Lasso · Shift+L Polygonal Lasso \
             (click points, double-click to close) · W Magic Wand. In the options bar choose New, Add, \
             Subtract or Intersect. Ctrl+A selects all, Ctrl+Shift+A deselects, Ctrl+Shift+I inverts. \
             Select > Modify > Feather softens edges; Select > Grow expands by a number of pixels.",
        )
        .with_shortcut("M / L / W"),
        HelpEntry::new(
            "Layers, groups and masks",
            "The Layers panel shows the stack bottom-to-top. Click a layer to make it active, \
             toggle visibility with the eye, drag the opacity slider, or pick one of the 19 blend modes. \
             Layer > New Adjustment Layer adds a non-destructive exposure/contrast/color adjustment \
             that affects everything below it. Layer > Layer Mask > Reveal Selection turns the \
             selection into a mask. Layer > Group Layers (Ctrl+G) groups the active layer.",
        ),
        HelpEntry::new(
            "Transform and canvas",
            "Image > Image Size resizes the whole document; Image > Canvas Size pads or crops the \
             frame; Image > Rotate / Flip transforms all layers. The Crop tool (C) trims the document \
             to the dragged rectangle. Zoom with the mouse wheel or Ctrl +/−, fit with Ctrl+0, \
             actual pixels with Ctrl+1. Space-drag or middle-drag pans.",
        ),
        HelpEntry::new(
            "Filters and adjustments",
            "Filter > Filter Gallery offers 15 filters with a live amount slider; Filter > Repeat \
             Last Filter re-applies the previous filter with the same settings. Adjustments are \
             available both as destructive menu commands and as adjustment layers. All filters \
             respect the active selection.",
        ),
        HelpEntry::new(
            "RAW, HDR and Photoshop files",
            "File > Open accepts PNG, JPEG, TIFF, WebP, GIF, BMP, TGA, QOI, EXR, HDR, PNM, ICO and \
             camera RAW files (DNG, CR2, NEF, ARW, RAF, ORF, RW2, PEF, SRW). RAW files open through \
             the Develop dialog with exposure and white-balance controls. PSD files import all \
             layers; File > Export > Photoshop PSD writes a layered PSD.",
        ),
        HelpEntry::new(
            "Plugins",
            "Plugins are sandboxed WebAssembly filters installed in the Solis plugins folder. \
             Plugins > Plugin Manager lists installed plugins with their parameters; enable one and \
             Filter > Plugins > <name> applies it as a new layer. Plugins cannot access the network \
             or your files.",
        ),
        HelpEntry::new(
            "Limitations of this build",
            "Known limits: no PSD text layers, no SVG import/export, no ICC profile colour \
             management, RAW demosaic is bilinear, and PSD export is 8-bit uncompressed. These are \
             documented in docs/limitations.md and in the About window.",
        ),
    ]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_roundtrip_through_settings() {
        let mut s = AppSettingsLite::default();
        let p = Prefs {
            feather: 7,
            export_quality: 80,
            ..Default::default()
        };
        p.write_into(&mut s);
        let back = Prefs::from_settings(&s);
        assert_eq!(back.feather, 7);
        assert_eq!(back.export_quality, 80);
    }

    #[test]
    fn prefs_default_from_null_extra() {
        let s = AppSettingsLite::default();
        let p = Prefs::from_settings(&s);
        assert_eq!(p.preview_pixels, 4_000_000);
    }

    #[test]
    fn filter_presets_are_named_and_ordered() {
        let v = filter_presets();
        assert!(v.len() >= 10);
        assert!(v.iter().any(|p| p.name == "Noir"));
    }

    #[test]
    fn touch_advances_revision() {
        let mut st = CanvasState::default();
        let r = st.revision;
        st.touch();
        assert_eq!(st.revision, r + 1);
    }

    #[test]
    fn notice_is_visible_until_expiry() {
        let mut st = CanvasState::default();
        st.notify("hello", true);
        assert_eq!(
            st.notice_visible().map(|(m, ok)| (m.as_str(), *ok)),
            Some(("hello", true))
        );
        st.notice_until_ms = 0;
        assert!(st.notice_visible().is_none());
    }

    #[test]
    fn help_entries_have_content() {
        let entries = help_entries();
        assert!(entries.len() >= 8);
        assert!(entries.iter().all(|e| !e.body.trim().is_empty()));
    }

    #[test]
    fn format_ms_switches_units() {
        assert_eq!(format_ms(250), "250 ms");
        assert_eq!(format_ms(1500), "1.50 s");
    }
}
