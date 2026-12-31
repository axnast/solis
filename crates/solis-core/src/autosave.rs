//! Crash-recovery autosave journal.
//!
//! Documents are serialized to a per-session journal file after edits. On startup,
//! [`RecoveryStore::pending`] lists journals that were never cleanly closed.

use crate::error::{read_file, write_file_atomic, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::{Path, PathBuf};

pub struct RecoveryStore {
    dir: PathBuf,
    app: String,
}

impl RecoveryStore {
    pub fn new(app: &str) -> Self {
        let dir = crate::paths::data_root().join("recovery").join(app);
        let _ = std::fs::create_dir_all(&dir);
        Self {
            dir,
            app: app.to_string(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn journal_path(&self, session_id: &str) -> PathBuf {
        self.dir.join(format!("{}.solis-journal.json", session_id))
    }

    /// Write a recovery journal for an in-progress session.
    pub fn checkpoint<T: Serialize>(&self, session_id: &str, doc: &T) -> Result<()> {
        let path = self.journal_path(session_id);
        let bytes = serde_json::to_vec(doc)?;
        write_file_atomic(&path, &bytes)
    }

    /// Remove a journal after a clean save/exit.
    pub fn clear(&self, session_id: &str) -> Result<()> {
        let path = self.journal_path(session_id);
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    /// List journals left behind by an unclean exit.
    pub fn pending(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("json")
                    && p.file_name()
                        .and_then(|s| s.to_str())
                        .map(|s| s.contains(".solis-journal"))
                        .unwrap_or(false)
                {
                    out.push(p);
                }
            }
        }
        out.sort();
        out
    }

    pub fn load<T: DeserializeOwned>(&self, path: &Path) -> Result<T> {
        let bytes = read_file(path)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn app_name(&self) -> &str {
        &self.app
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn journal_roundtrip() {
        let store = RecoveryStore::new("test-recovery");
        let id = format!("unit-{}", std::process::id());
        store.checkpoint(&id, &vec![1, 2, 3]).unwrap();
        assert!(store
            .pending()
            .iter()
            .any(|p| p.to_string_lossy().contains(&id)));
        store.clear(&id).unwrap();
    }
}
