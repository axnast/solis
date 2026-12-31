//! Shared document plumbing for Solis applications: project files, undo, autosave,
//! recent files, settings and file dialogs.
//!
//! Every app wraps its serializable document in [`ProjectHost`], which keeps the
//! document, its undo history, the on-disk path, the dirty flag and the autosave
//! journal in one place. Apps only implement editing and drawing.

use solis_core::autosave::RecoveryStore;
use solis_core::settings::{config_dir, load_settings, save_settings};
use solis_core::undo::UndoHistory;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// A document plus everything needed to persist, undo and recover it.
pub struct ProjectHost<D: Clone + serde::Serialize + serde::de::DeserializeOwned + Default> {
    pub doc: D,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    pub undo: UndoHistory<D>,
    pub recent: Vec<PathBuf>,
    pub app: String,
    pub autosave: RecoveryStore,
    pub session_id: String,
    pub last_autosave_ms: u64,
    pub autosave_interval_ms: u64,
    pub undo_bytes_limit: usize,
    pub settings_path: PathBuf,
    pub settings: AppSettingsLite,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AppSettingsLite {
    pub autosave_enabled: bool,
    pub undo_depth: u32,
    pub recent: Vec<PathBuf>,
    #[serde(default)]
    pub extra: serde_json::Value,
}

impl Default for AppSettingsLite {
    fn default() -> Self {
        Self {
            autosave_enabled: true,
            undo_depth: 48,
            recent: Vec::new(),
            extra: serde_json::Value::Null,
        }
    }
}

impl<D> ProjectHost<D>
where
    D: Clone + serde::Serialize + serde::de::DeserializeOwned + Default,
{
    pub fn new(app: &str, extension: &str) -> Self {
        let settings_path = config_dir(app).join("settings.json");
        let settings: AppSettingsLite = load_settings(&settings_path);
        let mut undo = UndoHistory::new(settings.undo_depth.max(4) as usize, 256 * 1024 * 1024);
        undo.coalesce_window_ms = 400;
        let pid = std::process::id();
        let session_id = format!("{app}-{pid}-{}", now_ms());
        let _ = extension;
        Self {
            doc: D::default(),
            path: None,
            dirty: false,
            undo,
            recent: settings.recent.clone(),
            app: app.to_string(),
            autosave: RecoveryStore::new(app),
            session_id,
            last_autosave_ms: 0,
            autosave_interval_ms: (settings.autosave_enabled as u64) * 60_000,
            undo_bytes_limit: 64 * 1024 * 1024,
            settings_path,
            settings,
        }
    }

    pub fn document_name(&self, ext: &str) -> String {
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| format!("Untitled.{ext}")),
            None => format!("Untitled.{ext}"),
        }
    }

    /// Record the current document in undo history before mutating it.
    pub fn checkpoint(&mut self, label: &str, bytes: usize) {
        self.undo.push(label, self.doc.clone(), bytes, now_ms());
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo.undo(self.doc.clone(), 0, now_ms()) {
            self.doc = prev;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.undo.redo(self.doc.clone(), 0, now_ms()) {
            self.doc = next;
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// Save to the current path, or to `path` when given. Updates recent files.
    pub fn save_to(&mut self, path: &Path) -> solis_core::Result<()> {
        let data = serde_json::to_vec_pretty(&self.doc)?;
        solis_core::error::write_file_atomic(path, &data)?;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        solis_core::recent::push_recent(&mut self.recent, path, 20);
        self.settings.recent = self.recent.clone();
        let _ = save_settings(&self.settings_path, &self.settings);
        let _ = self.autosave.clear(&self.session_id);
        Ok(())
    }

    pub fn open_from(&mut self, path: &Path) -> solis_core::Result<()> {
        let bytes = solis_core::error::read_file(path)?;
        let doc: D = serde_json::from_slice(&bytes)?;
        self.doc = doc;
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        self.undo.clear();
        solis_core::recent::push_recent(&mut self.recent, path, 20);
        self.settings.recent = self.recent.clone();
        let _ = save_settings(&self.settings_path, &self.settings);
        Ok(())
    }

    /// New empty document, clearing undo history.
    pub fn new_document(&mut self) {
        self.doc = D::default();
        self.path = None;
        self.dirty = false;
        self.undo.clear();
    }

    /// Periodically write a recovery journal while the document is dirty.
    /// Returns true if a checkpoint was written this call.
    pub fn maybe_autosave(&mut self) -> bool {
        if self.autosave_interval_ms == 0 || !self.dirty {
            return false;
        }
        let t = now_ms();
        if t.saturating_sub(self.last_autosave_ms) >= self.autosave_interval_ms {
            self.last_autosave_ms = t;
            let _ = self.autosave.checkpoint(&self.session_id, &self.doc);
            return true;
        }
        false
    }

    /// Clear the recovery journal (called on clean exit).
    pub fn close(&mut self) {
        if !self.dirty {
            let _ = self.autosave.clear(&self.session_id);
        }
    }

    /// Pending recovery journals for this app (from previous unclean exits).
    pub fn pending_recovery(&self) -> Vec<PathBuf> {
        self.autosave.pending()
    }
}

/// Open a native "open file" dialog with the given extension filter.
pub fn pick_open(title: &str, filters: &[(&str, &[&str])]) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new().set_title(title);
    for (name, exts) in filters {
        d = d.add_filter(*name, exts);
    }
    d.pick_file()
}

/// Open a native "save file" dialog.
pub fn pick_save(title: &str, default_name: &str, filters: &[(&str, &[&str])]) -> Option<PathBuf> {
    let mut d = rfd::FileDialog::new()
        .set_title(title)
        .set_file_name(default_name);
    for (name, exts) in filters {
        d = d.add_filter(*name, exts);
    }
    d.save_file()
}

/// Run a background job with progress on a worker thread, returning a channel to poll.
pub struct BackgroundJob<T: Send + 'static> {
    rx: std::sync::mpsc::Receiver<JobUpdate<T>>,
    pub label: String,
    pub progress: std::sync::Arc<solis_core::jobs::Progress>,
}

pub enum JobUpdate<T> {
    Progress(f32),
    Done(Result<T, String>),
}

impl<T: Send + 'static> BackgroundJob<T> {
    pub fn spawn<F>(label: &str, f: F) -> Self
    where
        F: FnOnce(&solis_core::jobs::Progress) -> Result<T, String> + Send + 'static,
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let progress = std::sync::Arc::new(solis_core::jobs::Progress::new());
        let p = progress.clone();
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            let res = f(&p);
            let _ = tx2.send(JobUpdate::Done(res));
        });
        // Forward progress updates from the shared token on demand.
        let _ = tx;
        Self {
            rx,
            label: label.to_string(),
            progress,
        }
    }

    pub fn poll(&self) -> Option<Result<T, String>> {
        loop {
            match self.rx.try_recv() {
                Ok(JobUpdate::Done(r)) => return Some(r),
                Ok(JobUpdate::Progress(_)) => continue,
                Err(std::sync::mpsc::TryRecvError::Empty) => return None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return None,
            }
        }
    }

    pub fn cancel(&self) {
        self.progress.cancel();
    }

    pub fn fraction(&self) -> f32 {
        self.progress.fraction()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
    struct Doc {
        value: i32,
    }

    #[test]
    fn project_roundtrip_and_undo() {
        let dir = std::env::temp_dir().join(format!("solis-ui-project-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("doc.json");
        let mut host: ProjectHost<Doc> = ProjectHost::new("SolisUiTest", "json");
        host.checkpoint("set", 16);
        host.doc.value = 5;
        assert!(host.dirty);
        assert!(host.undo());
        assert_eq!(host.doc.value, 0);
        assert!(host.redo());
        assert_eq!(host.doc.value, 5);
        host.save_to(&path).unwrap();
        assert!(!host.dirty);
        host.doc.value = 9;
        host.open_from(&path).unwrap();
        assert_eq!(host.doc.value, 5);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
