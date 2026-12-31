//! Generic, bounded undo/redo history.
//!
//! Documents store lightweight snapshot or delta objects. The history enforces a memory
//! budget (bytes) and an entry count so long sessions cannot grow without bound.

use std::collections::VecDeque;

pub struct UndoHistory<T> {
    undo: VecDeque<Entry<T>>,
    redo: Vec<Entry<T>>,
    max_entries: usize,
    max_bytes: usize,
    bytes: usize,
    /// Optional limit on entries (0 = unlimited by count).
    pub coalesce_window_ms: u64,
    last_stamp_ms: u64,
}

struct Entry<T> {
    label: String,
    state: T,
    bytes: usize,
    stamp_ms: u64,
}

impl<T: Clone> UndoHistory<T> {
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            max_entries,
            max_bytes,
            bytes: 0,
            coalesce_window_ms: 0,
            last_stamp_ms: 0,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.back().map(|e| e.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|e| e.label.as_str())
    }
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }
    pub fn redo_depth(&self) -> usize {
        self.redo.len()
    }
    pub fn bytes_used(&self) -> usize {
        self.bytes
    }

    /// Record a new state, discarding the redo stack.
    /// `bytes` is an estimated retained size of `state`.
    pub fn push(&mut self, label: impl Into<String>, state: T, bytes: usize, now_ms: u64) {
        let label = label.into();
        // Coalescing: merge rapid same-label edits (e.g. slider drags) into one entry.
        if self.coalesce_window_ms > 0 {
            if let Some(last) = self.undo.back_mut() {
                if last.label == label
                    && now_ms.saturating_sub(last.stamp_ms) <= self.coalesce_window_ms
                {
                    last.state = state;
                    last.stamp_ms = now_ms;
                    return;
                }
            }
        }
        self.redo.clear();
        // redo entries were accounted in `bytes`; recompute total below.
        let entry = Entry {
            label: label.clone(),
            state,
            bytes,
            stamp_ms: now_ms,
        };
        self.undo.push_back(entry);
        self.enforce_limits();
        self.recompute_bytes();
    }

    /// Undo: returns the state to restore and stores `current` for redo.
    pub fn undo(&mut self, current: T, current_bytes: usize, now_ms: u64) -> Option<T> {
        let popped = self.undo.pop_back()?;
        let restore = popped.state.clone();
        self.redo.push(Entry {
            label: popped.label,
            state: current,
            bytes: current_bytes,
            stamp_ms: now_ms,
        });
        self.enforce_limits();
        self.recompute_bytes();
        Some(restore)
    }

    pub fn redo(&mut self, current: T, current_bytes: usize, now_ms: u64) -> Option<T> {
        let popped = self.redo.pop()?;
        let restore = popped.state.clone();
        self.undo.push_back(Entry {
            label: popped.label,
            state: current,
            bytes: current_bytes,
            stamp_ms: now_ms,
        });
        self.enforce_limits();
        self.recompute_bytes();
        Some(restore)
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.bytes = 0;
    }

    fn enforce_limits(&mut self) {
        if self.max_entries > 0 {
            while self.undo.len() > self.max_entries {
                self.undo.pop_front();
            }
            while self.redo.len() > self.max_entries {
                self.redo.remove(0);
            }
        }
        // Byte budget: evict oldest undo entries first (never the newest one).
        if self.max_bytes > 0 {
            loop {
                let total = self.total_bytes();
                if total <= self.max_bytes || self.undo.len() <= 1 {
                    break;
                }
                self.undo.pop_front();
            }
        }
    }

    fn total_bytes(&self) -> usize {
        self.undo.iter().map(|e| e.bytes).sum::<usize>()
            + self.redo.iter().map(|e| e.bytes).sum::<usize>()
    }

    fn recompute_bytes(&mut self) {
        self.bytes = self.total_bytes();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_roundtrip() {
        let mut h: UndoHistory<i32> = UndoHistory::new(100, 1_000_000);
        h.push("a", 1, 4, 0);
        h.push("b", 2, 4, 10);
        assert_eq!(h.undo(3, 4, 20), Some(2));
        assert_eq!(h.redo(2, 4, 30), Some(3));
    }

    #[test]
    fn bounded_by_bytes() {
        let mut h: UndoHistory<Vec<u8>> = UndoHistory::new(100, 100);
        for i in 0..10 {
            h.push("x", vec![i as u8; 30], 30, i);
        }
        assert!(h.bytes_used() <= 130, "bytes={}", h.bytes_used());
        assert!(h.can_undo());
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut h: UndoHistory<i32> = UndoHistory::new(100, 100000);
        h.push("a", 1, 4, 0);
        h.undo(2, 4, 1);
        assert!(h.can_redo());
        h.push("b", 5, 4, 2);
        assert!(!h.can_redo());
    }
}
