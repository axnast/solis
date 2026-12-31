//! Application shell: menu bar, status bar, offline help, shortcuts window, theme switching.
//!
//! Every Solis app uses [`AppShell::show`] so menus, shortcuts and help behave identically.

use crate::help::{self, HelpEntry};
use crate::theme::Theme;
use solis_core::shortcuts::{KeyChord, ShortcutMap};
use std::collections::BTreeMap;

/// Commands the shell can emit. Apps handle what they care about and ignore the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellAction {
    New,
    Open,
    Save,
    SaveAs,
    Import,
    Export,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
    Deselect,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    Zoom100,
    Preferences,
    ToggleHelp,
    ToggleShortcuts,
    ToggleTheme,
    Quit,
    /// Application-specific menu item identified by a string key.
    Custom(String),
}

pub struct MenuSpec {
    pub title: &'static str,
    pub items: Vec<MenuItem>,
}

pub struct MenuItem {
    pub label: &'static str,
    pub action: ShellAction,
    /// Shortcut label shown right-aligned (e.g. "Ctrl+S"); `None` hides it.
    pub shortcut: Option<String>,
    /// Render a separator before this item.
    pub separator_before: bool,
}

impl MenuItem {
    pub fn new(label: &'static str, action: ShellAction) -> Self {
        Self {
            label,
            action,
            shortcut: None,
            separator_before: false,
        }
    }
    pub fn with_shortcut(mut self, s: &str) -> Self {
        self.shortcut = Some(s.to_string());
        self
    }
    pub fn separator(mut self) -> Self {
        self.separator_before = true;
        self
    }
}

/// Shared state of the shell.
pub struct AppShell {
    pub app_name: String,
    pub app_version: String,
    /// Branding id for the app's mark (see [`crate::branding`]); empty = core mark.
    pub app_id: String,
    pub theme: Theme,
    pub show_help: bool,
    pub show_shortcuts: bool,
    pub show_about: bool,
    /// Whether the "Solis family" mark window is open.
    pub show_family: bool,
    pub help_entries: Vec<HelpEntry>,
    pub shortcuts: ShortcutMap,
    /// App-supplied menu definitions (in addition to the standard File/Edit/View/Help).
    pub menus: Vec<MenuSpec>,
    pub status: String,
    pub progress: Option<f32>,
    /// Show a "not implemented" note for unavailable actions (honest UI).
    pub last_unavailable: Option<String>,
}

impl AppShell {
    pub fn new(app_name: &str, app_version: &str) -> Self {
        let mut shortcuts = ShortcutMap::new();
        shortcuts.register("new", "New document", KeyChord::ctrl("N"), "File");
        shortcuts.register("open", "Open", KeyChord::ctrl("O"), "File");
        shortcuts.register("save", "Save", KeyChord::ctrl("S"), "File");
        shortcuts.register("save_as", "Save As", KeyChord::ctrl_shift("S"), "File");
        shortcuts.register("export", "Export", KeyChord::ctrl_shift("E"), "File");
        shortcuts.register("undo", "Undo", KeyChord::ctrl("Z"), "Edit");
        shortcuts.register("redo", "Redo", KeyChord::ctrl_shift("Z"), "Edit");
        shortcuts.register("cut", "Cut", KeyChord::ctrl("X"), "Edit");
        shortcuts.register("copy", "Copy", KeyChord::ctrl("C"), "Edit");
        shortcuts.register("paste", "Paste", KeyChord::ctrl("V"), "Edit");
        shortcuts.register("delete", "Delete", KeyChord::plain("Delete"), "Edit");
        shortcuts.register("select_all", "Select All", KeyChord::ctrl("A"), "Edit");
        shortcuts.register("deselect", "Deselect", KeyChord::ctrl_shift("A"), "Edit");
        shortcuts.register("zoom_in", "Zoom In", KeyChord::ctrl("+"), "View");
        shortcuts.register("zoom_out", "Zoom Out", KeyChord::ctrl("-"), "View");
        shortcuts.register("zoom_fit", "Fit to Window", KeyChord::ctrl("0"), "View");
        shortcuts.register("zoom_100", "Actual Size", KeyChord::ctrl("1"), "View");
        shortcuts.register("preferences", "Preferences", KeyChord::ctrl(","), "Edit");
        shortcuts.register(
            "shortcuts",
            "Keyboard Shortcuts",
            KeyChord::plain("F1"),
            "Help",
        );
        shortcuts.register("quit", "Quit", KeyChord::ctrl("Q"), "File");
        Self {
            app_name: app_name.to_string(),
            app_version: app_version.to_string(),
            app_id: String::new(),
            theme: Theme::Dark,
            show_help: false,
            show_shortcuts: false,
            show_about: false,
            show_family: false,
            help_entries: Vec::new(),
            shortcuts,
            menus: Vec::new(),
            status: "Ready".into(),
            progress: None,
            last_unavailable: None,
        }
    }

    /// Attach the app's brand mark (id without the `solis-` prefix).
    pub fn with_brand(mut self, id: &str) -> Self {
        self.app_id = id.to_string();
        self
    }

    pub fn add_menu(&mut self, menu: MenuSpec) {
        self.menus.push(menu);
    }

    /// Add offline help topics (rendered in the Help window).
    pub fn set_help(&mut self, entries: Vec<HelpEntry>) {
        self.help_entries = entries;
    }

    /// Register an app-specific shortcut and return its display label.
    pub fn register_shortcut(
        &mut self,
        action: &str,
        description: &str,
        chord: KeyChord,
        category: &'static str,
    ) {
        self.shortcuts
            .register(action, description, chord, category);
    }

    /// Map a shortcut key name (from `KeyChord`) to egui's key.
    fn egui_key(key: &str) -> Option<egui::Key> {
        egui::Key::from_name(key)
    }

    /// Process global keyboard shortcuts from egui input. Returns the triggered action.
    pub fn poll_shortcuts(&self, ctx: &egui::Context) -> Option<ShellAction> {
        let mut triggered = None;
        ctx.input_mut(|i| {
            let map: [(&str, ShellAction); 18] = [
                ("new", ShellAction::New),
                ("open", ShellAction::Open),
                ("save", ShellAction::Save),
                ("save_as", ShellAction::SaveAs),
                ("export", ShellAction::Export),
                ("undo", ShellAction::Undo),
                ("redo", ShellAction::Redo),
                ("cut", ShellAction::Cut),
                ("copy", ShellAction::Copy),
                ("paste", ShellAction::Paste),
                ("delete", ShellAction::Delete),
                ("select_all", ShellAction::SelectAll),
                ("deselect", ShellAction::Deselect),
                ("zoom_in", ShellAction::ZoomIn),
                ("zoom_out", ShellAction::ZoomOut),
                ("zoom_fit", ShellAction::ZoomFit),
                ("zoom_100", ShellAction::Zoom100),
                ("preferences", ShellAction::Preferences),
            ];
            for (action, shell_action) in map {
                let Some(binding) = self
                    .shortcuts
                    .bindings()
                    .iter()
                    .find(|b| b.action == action)
                else {
                    continue;
                };
                let Some(key) = Self::egui_key(binding.chord.key) else {
                    continue;
                };
                let mods = egui::Modifiers {
                    command: binding.chord.ctrl,
                    ctrl: binding.chord.ctrl,
                    shift: binding.chord.shift,
                    alt: binding.chord.alt,
                    mac_cmd: binding.chord.ctrl,
                };
                if i.consume_key(mods, key) {
                    triggered = Some(shell_action);
                    break;
                }
            }
            if triggered.is_none() && i.consume_key(egui::Modifiers::NONE, egui::Key::F1) {
                triggered = Some(ShellAction::ToggleShortcuts);
            }
        });
        triggered
    }

    /// Draw the standard menu bar. Returns an action if a menu item was clicked.
    pub fn menu_bar(&mut self, ui: &mut egui::Ui) -> Option<ShellAction> {
        let mut action = None;
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if menu_item(ui, "New", "Ctrl+N") {
                    action = Some(ShellAction::New);
                }
                if menu_item(ui, "Open…", "Ctrl+O") {
                    action = Some(ShellAction::Open);
                }
                ui.separator();
                if menu_item(ui, "Save", "Ctrl+S") {
                    action = Some(ShellAction::Save);
                }
                if menu_item(ui, "Save As…", "Ctrl+Shift+S") {
                    action = Some(ShellAction::SaveAs);
                }
                ui.separator();
                if menu_item(ui, "Import…", "") {
                    action = Some(ShellAction::Import);
                }
                if menu_item(ui, "Export…", "Ctrl+Shift+E") {
                    action = Some(ShellAction::Export);
                }
                ui.separator();
                if menu_item(ui, "Quit", "Ctrl+Q") {
                    action = Some(ShellAction::Quit);
                }
            });
            ui.menu_button("Edit", |ui| {
                if menu_item(ui, "Undo", "Ctrl+Z") {
                    action = Some(ShellAction::Undo);
                }
                if menu_item(ui, "Redo", "Ctrl+Shift+Z") {
                    action = Some(ShellAction::Redo);
                }
                ui.separator();
                if menu_item(ui, "Cut", "Ctrl+X") {
                    action = Some(ShellAction::Cut);
                }
                if menu_item(ui, "Copy", "Ctrl+C") {
                    action = Some(ShellAction::Copy);
                }
                if menu_item(ui, "Paste", "Ctrl+V") {
                    action = Some(ShellAction::Paste);
                }
                if menu_item(ui, "Delete", "Del") {
                    action = Some(ShellAction::Delete);
                }
                ui.separator();
                if menu_item(ui, "Select All", "Ctrl+A") {
                    action = Some(ShellAction::SelectAll);
                }
                if menu_item(ui, "Deselect", "Ctrl+Shift+A") {
                    action = Some(ShellAction::Deselect);
                }
                ui.separator();
                if menu_item(ui, "Preferences…", "Ctrl+,") {
                    action = Some(ShellAction::Preferences);
                }
            });
            ui.menu_button("View", |ui| {
                if menu_item(ui, "Zoom In", "Ctrl++") {
                    action = Some(ShellAction::ZoomIn);
                }
                if menu_item(ui, "Zoom Out", "Ctrl+-") {
                    action = Some(ShellAction::ZoomOut);
                }
                if menu_item(ui, "Fit to Window", "Ctrl+0") {
                    action = Some(ShellAction::ZoomFit);
                }
                if menu_item(ui, "Actual Size", "Ctrl+1") {
                    action = Some(ShellAction::Zoom100);
                }
                ui.separator();
                if menu_item(ui, "Toggle Theme", "") {
                    action = Some(ShellAction::ToggleTheme);
                }
            });
            // App-specific menus
            for m in &self.menus {
                let title = m.title;
                let items = &m.items;
                ui.menu_button(title, |ui| {
                    for it in items {
                        if it.separator_before {
                            ui.separator();
                        }
                        if menu_item(ui, it.label, it.shortcut.as_deref().unwrap_or("")) {
                            action = Some(it.action.clone());
                        }
                    }
                });
            }
            ui.menu_button("Help", |ui| {
                if menu_item(ui, "User Guide", "F2") {
                    action = Some(ShellAction::ToggleHelp);
                }
                if menu_item(ui, "Keyboard Shortcuts", "F1") {
                    action = Some(ShellAction::ToggleShortcuts);
                }
                ui.separator();
                if menu_item(ui, "Solis family…", "") {
                    self.show_family = true;
                }
                if menu_item(ui, "About", "") {
                    self.show_about = true;
                }
            });
        });
        action
    }

    /// Draw the status bar (bottom).
    pub fn status_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.status);
            if let Some(p) = self.progress {
                ui.add_space(12.0);
                ui.add(egui::ProgressBar::new(p.clamp(0.0, 1.0)).desired_width(160.0));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(format!("Solis {} v{}", self.app_name, self.app_version));
                if let Some(h) = crate::branding::texture(ui.ctx(), &self.app_id) {
                    ui.add(egui::Image::new((h.id(), egui::vec2(16.0, 16.0))));
                }
            });
        });
    }

    /// Render floating help, shortcuts, and about windows.
    pub fn windows(&mut self, ctx: &egui::Context) {
        if self.show_help {
            let mut open = self.show_help;
            egui::Window::new(format!("{} — User Guide (offline)", self.app_name))
                .open(&mut open)
                .default_size([560.0, 460.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        help::render_entries(ui, &self.help_entries);
                    });
                });
            self.show_help = open;
        }
        if self.show_shortcuts {
            let mut open = self.show_shortcuts;
            egui::Window::new("Keyboard Shortcuts")
                .open(&mut open)
                .default_size([460.0, 520.0])
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let mut by_cat: BTreeMap<&str, Vec<(&str, String)>> = BTreeMap::new();
                        for b in self.shortcuts.bindings() {
                            by_cat
                                .entry(b.category)
                                .or_default()
                                .push((b.description.as_str(), b.chord.label()));
                        }
                        for (cat, items) in by_cat {
                            ui.strong(cat);
                            egui::Grid::new(format!("shortcuts-{cat}"))
                                .num_columns(2)
                                .striped(true)
                                .show(ui, |ui| {
                                    for (desc, chord) in items {
                                        ui.label(desc);
                                        ui.monospace(chord);
                                        ui.end_row();
                                    }
                                });
                            ui.add_space(8.0);
                        }
                    });
                });
            self.show_shortcuts = open;
        }
        if self.show_about {
            let mut open = self.show_about;
            egui::Window::new("About")
                .open(&mut open)
                .resizable(false)
                .show(ctx, |ui| {
                    let mark = crate::branding::mark(&self.app_id);
                    ui.horizontal(|ui| {
                        if let Some(h) = crate::branding::texture(ctx, &self.app_id) {
                            ui.add(egui::Image::new((h.id(), egui::vec2(96.0, 96.0))));
                        }
                        ui.vertical(|ui| {
                            ui.heading(format!("Solis {}", self.app_name));
                            ui.label(format!("Version {}", self.app_version));
                            if let Some(m) = mark {
                                ui.label(
                                    egui::RichText::new(format!("App tag: {}", m.initials))
                                        .monospace(),
                                );
                            }
                        });
                    });
                    ui.separator();
                    ui.label("Part of the Solis creative ecosystem.");
                    ui.label("Runs entirely offline. No accounts, telemetry or network access.");
                    ui.label("License: MIT.");
                });
            self.show_about = open;
        }
        if self.show_family {
            let mut open = self.show_family;
            egui::Window::new("Solis family")
                .open(&mut open)
                .default_size([520.0, 460.0])
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(h) = crate::branding::texture(ctx, "") {
                            ui.add(egui::Image::new((h.id(), egui::vec2(72.0, 72.0))));
                        }
                        ui.vertical(|ui| {
                            ui.heading("Solis");
                            ui.label(
                                egui::RichText::new("One ecosystem, one design language.").weak(),
                            );
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        egui::Grid::new("solis-family")
                            .num_columns(3)
                            .spacing([14.0, 10.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for m in crate::branding::APP_MARKS {
                                    match crate::branding::texture(ctx, m.id) {
                                        Some(h) => {
                                            ui.add(egui::Image::new((
                                                h.id(),
                                                egui::vec2(48.0, 48.0),
                                            )));
                                        }
                                        None => {
                                            ui.label("—");
                                        }
                                    }
                                    ui.label(egui::RichText::new(m.name).strong());
                                    ui.label(egui::RichText::new(m.initials).monospace().weak());
                                    ui.end_row();
                                }
                            });
                    });
                });
            self.show_family = open;
        }
    }

    /// Handle a shell action that needs no app-specific logic. Returns true if consumed.
    pub fn handle_common(&mut self, action: &ShellAction, ctx: &egui::Context) -> bool {
        match action {
            ShellAction::ToggleTheme => {
                self.theme = match self.theme {
                    Theme::Dark => Theme::Light,
                    Theme::Light => Theme::Contrast,
                    Theme::Contrast => Theme::Dark,
                };
                self.theme.apply(ctx);
                true
            }
            ShellAction::ToggleHelp => {
                self.show_help = !self.show_help;
                true
            }
            ShellAction::ToggleShortcuts => {
                self.show_shortcuts = !self.show_shortcuts;
                true
            }
            ShellAction::Quit => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                true
            }
            _ => false,
        }
    }
}

fn menu_item(ui: &mut egui::Ui, label: &str, shortcut: &str) -> bool {
    let text = if shortcut.is_empty() {
        label.to_string()
    } else {
        format!("{label}\t{shortcut}")
    };
    let resp = ui.button(text);
    if resp.clicked() {
        ui.close();
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_registers_default_shortcuts() {
        let shell = AppShell::new("Test", "0.1.0");
        assert!(shell.shortcuts.label_for("save").unwrap().contains('S'));
        assert_eq!(shell.shortcuts.by_category("Edit").len(), 9);
    }

    #[test]
    fn theme_cycles() {
        let mut s = AppShell::new("T", "0");
        assert_eq!(s.theme, Theme::Dark);
        let ctx = egui::Context::default();
        s.handle_common(&ShellAction::ToggleTheme, &ctx);
        assert_eq!(s.theme, Theme::Light);
        s.handle_common(&ShellAction::ToggleTheme, &ctx);
        assert_eq!(s.theme, Theme::Contrast);
    }
}
