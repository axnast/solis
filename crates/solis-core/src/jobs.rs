//! Cancellable background jobs with a simple progress model.
//!
//! No threads are spawned implicitly: callers decide where work runs. A [`JobHandle`]
//! exposes a cooperative cancellation flag that long-running loops poll.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    pub fn reset(&self) {
        self.0.store(false, Ordering::Relaxed);
    }
}
impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

/// Shared progress reporter (0..=1000 permille) paired with a cancel token.
#[derive(Clone)]
pub struct Progress {
    token: CancelToken,
    permille: Arc<AtomicU32>,
    stage: Arc<std::sync::Mutex<String>>,
}

impl Progress {
    pub fn new() -> Self {
        Self {
            token: CancelToken::new(),
            permille: Arc::new(AtomicU32::new(0)),
            stage: Arc::new(std::sync::Mutex::new(String::new())),
        }
    }
    pub fn cancel(&self) {
        self.token.cancel();
    }
    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }
    pub fn token(&self) -> CancelToken {
        self.token.clone()
    }
    /// Set progress in permille (0..1000).
    pub fn set_permille(&self, v: u32) {
        self.permille.store(v.min(1000), Ordering::Relaxed);
    }
    pub fn permille(&self) -> u32 {
        self.permille.load(Ordering::Relaxed)
    }
    pub fn fraction(&self) -> f32 {
        self.permille() as f32 / 1000.0
    }
    pub fn set_stage(&self, s: impl Into<String>) {
        if let Ok(mut g) = self.stage.lock() {
            *g = s.into();
        }
    }
    pub fn stage(&self) -> String {
        self.stage.lock().map(|g| g.clone()).unwrap_or_default()
    }
    /// Check cancellation and return `Err(SolisError::Cancelled)` if requested.
    pub fn check(&self) -> crate::Result<()> {
        if self.is_cancelled() {
            Err(crate::SolisError::Cancelled)
        } else {
            Ok(())
        }
    }
}
impl Default for Progress {
    fn default() -> Self {
        Self::new()
    }
}

/// Compute a bounded worker count from the global budget and available parallelism.
pub fn effective_workers(requested: usize, budget_permille: u16) -> usize {
    let hw = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let scaled = (hw * budget_permille as usize / 1000).max(1);
    requested.min(scaled).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancel_roundtrip() {
        let p = Progress::new();
        assert!(p.check().is_ok());
        p.cancel();
        assert!(p.check().is_err());
    }
    #[test]
    fn workers_bounded() {
        assert!(effective_workers(64, 500) >= 1);
    }
}
