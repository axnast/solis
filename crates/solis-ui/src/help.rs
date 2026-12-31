//! Offline help system: structured topics embedded in each application binary.

#[derive(Debug, Clone)]
pub struct HelpEntry {
    pub title: String,
    pub body: String,
    /// Optional keyboard shortcut hint shown next to the title.
    pub shortcut: Option<String>,
}

impl HelpEntry {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            shortcut: None,
        }
    }
    pub fn with_shortcut(mut self, s: impl Into<String>) -> Self {
        self.shortcut = Some(s.into());
        self
    }
}

/// Render help entries as collapsible sections.
pub fn render_entries(ui: &mut egui::Ui, entries: &[HelpEntry]) {
    if entries.is_empty() {
        ui.label("No help topics are registered for this application.");
        return;
    }
    for e in entries {
        let header = match &e.shortcut {
            Some(s) => format!("{}  ({})", e.title, s),
            None => e.title.clone(),
        };
        egui::CollapsingHeader::new(header)
            .default_open(false)
            .show(ui, |ui| {
                ui.label(&e.body);
            });
    }
}

/// Search help entries by substring (case-insensitive) in title or body.
pub fn search_entries<'a>(entries: &'a [HelpEntry], query: &str) -> Vec<&'a HelpEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return entries.iter().collect();
    }
    entries
        .iter()
        .filter(|e| e.title.to_lowercase().contains(&q) || e.body.to_lowercase().contains(&q))
        .collect()
}

/// Standard help topics shared by all applications.
pub fn common_entries(app_name: &str) -> Vec<HelpEntry> {
    vec![
        HelpEntry::new(
            format!("Welcome to {app_name}"),
            "Solis applications run completely offline. Your documents are stored on this computer only. \
             No account is required and no data leaves your machine.",
        ),
        HelpEntry::new(
            "Files and projects",
            "Use File > New to start a project, File > Open to load a native project file, and \
             File > Save / Save As to write it back. Import brings in external assets (images, video, audio, PDF); \
             Export writes a deliverable format.",
        )
        .with_shortcut("Ctrl+N / Ctrl+O / Ctrl+S"),
        HelpEntry::new(
            "Undo and redo",
            "Every edit is recorded in the undo history. Use Ctrl+Z to undo and Ctrl+Shift+Z to redo. \
             The history depth is configurable in Preferences to keep memory usage bounded.",
        )
        .with_shortcut("Ctrl+Z / Ctrl+Shift+Z"),
        HelpEntry::new(
            "Autosave and recovery",
            "Work is autosaved at a configurable interval to the local Solis recovery folder. \
             If the application closes unexpectedly, the next launch offers to restore the most recent autosave.",
        ),
        HelpEntry::new(
            "Themes and accessibility",
            "View > Toggle Theme cycles Dark, Light and High Contrast. All panels are resizable and keyboard focus \
             follows the standard platform order.",
        ),
        HelpEntry::new(
            "Plugins",
            "Plugins are sandboxed WebAssembly modules. Install them from the plugin manager; each plugin declares \
             the capabilities it needs and runs with memory and instruction limits.",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_finds_topic() {
        let entries = common_entries("Solis Test");
        let hits = search_entries(&entries, "autosave");
        assert_eq!(hits.len(), 1);
        assert!(hits[0].title.contains("Autosave"));
    }
    #[test]
    fn empty_query_returns_all() {
        let entries = common_entries("X");
        assert_eq!(search_entries(&entries, "  ").len(), entries.len());
    }
}
