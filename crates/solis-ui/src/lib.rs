//! Solis UI — one design language for every Solis application.
//!
//! Built on `egui`/`eframe` (immediate mode, no web runtime). Applications embed the
//! [`AppShell`] to get the menu bar, status bar, offline help, shortcut reference and
//! consistent dark/light theme for free, and draw their workspace in the closure.

pub mod branding;
pub mod canvas;
pub mod color_picker;
pub mod curve_editor;
pub mod help;
pub mod histogram;
pub mod icons;
pub mod project;
pub mod shell;
pub mod theme;
pub mod timeline;
pub mod widgets;

pub use canvas::CanvasView;
pub use color_picker::ColorPicker;
pub use curve_editor::CurveEditor;
pub use histogram::Histogram;
pub use shell::{AppShell, ShellAction};
pub use theme::Theme;
pub use timeline::TimelineStrip;
