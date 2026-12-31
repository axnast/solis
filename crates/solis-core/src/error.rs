use std::fmt;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum SolisError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("unsupported format: {0}")]
    UnsupportedFormat(String),
    #[error("corrupt or invalid data: {0}")]
    InvalidData(String),
    #[error("operation cancelled")]
    Cancelled,
    #[error("resource limit exceeded: {0}")]
    ResourceLimit(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("{0}")]
    Other(String),
}

impl SolisError {
    pub fn other(msg: impl fmt::Display) -> Self {
        SolisError::Other(msg.to_string())
    }
    pub fn invalid(msg: impl fmt::Display) -> Self {
        SolisError::InvalidData(msg.to_string())
    }
    pub fn unsupported(msg: impl fmt::Display) -> Self {
        SolisError::UnsupportedFormat(msg.to_string())
    }
    /// Whether retrying the same operation could plausibly succeed.
    pub fn is_transient(&self) -> bool {
        matches!(self, SolisError::Io(_))
    }
}

impl From<String> for SolisError {
    fn from(s: String) -> Self {
        SolisError::Other(s)
    }
}
impl From<&str> for SolisError {
    fn from(s: &str) -> Self {
        SolisError::Other(s.to_string())
    }
}

pub type Result<T> = std::result::Result<T, SolisError>;

/// Attach a path to an I/O error for better diagnostics.
pub fn io_err(path: &std::path::Path, e: std::io::Error) -> SolisError {
    SolisError::Io(std::io::Error::new(
        e.kind(),
        format!("{}: {}", path.display(), e),
    ))
}

/// Convenience helper: read a whole file with contextual error.
pub fn read_file(path: &std::path::Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| io_err(path, e))
}

/// Convenience helper: write atomically via a temp file + rename in the same directory.
pub fn write_file_atomic(path: &std::path::Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
        }
    }
    let tmp: PathBuf = {
        let mut name = path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        name.push(".solis-tmp");
        path.with_file_name(name)
    };
    std::fs::write(&tmp, data).map_err(|e| io_err(&tmp, e))?;
    // Windows rename over existing file: remove first as fallback.
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(_) => {
            let _ = std::fs::remove_file(path);
            std::fs::rename(&tmp, path).map_err(|e| io_err(path, e))
        }
    }
}
