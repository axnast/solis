//! Keyboard shortcut registry with platform-aware modifier labels and conflict detection.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Key identifier, e.g. "S", "Z", "F1", "Delete".
    pub key: &'static str,
}

impl KeyChord {
    pub const fn ctrl(key: &'static str) -> Self {
        Self {
            ctrl: true,
            shift: false,
            alt: false,
            key,
        }
    }
    pub const fn ctrl_shift(key: &'static str) -> Self {
        Self {
            ctrl: true,
            shift: true,
            alt: false,
            key,
        }
    }
    pub const fn plain(key: &'static str) -> Self {
        Self {
            ctrl: false,
            shift: false,
            alt: false,
            key,
        }
    }
    pub fn label(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        s.push_str(self.key);
        s
    }
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub action: String,
    pub description: String,
    pub chord: KeyChord,
    pub category: &'static str,
}

pub struct ShortcutMap {
    bindings: Vec<Binding>,
    index: HashMap<KeyChord, usize>,
}

impl ShortcutMap {
    pub fn new() -> Self {
        Self {
            bindings: Vec::new(),
            index: HashMap::new(),
        }
    }

    /// Register a shortcut; returns false (and keeps the existing binding) on conflict.
    pub fn register(
        &mut self,
        action: &str,
        description: &str,
        chord: KeyChord,
        category: &'static str,
    ) -> bool {
        if self.index.contains_key(&chord) {
            return false;
        }
        let idx = self.bindings.len();
        self.bindings.push(Binding {
            action: action.to_string(),
            description: description.to_string(),
            chord,
            category,
        });
        self.index.insert(chord, idx);
        true
    }

    pub fn lookup(&self, chord: &KeyChord) -> Option<&str> {
        self.index
            .get(chord)
            .map(|&i| self.bindings[i].action.as_str())
    }

    pub fn bindings(&self) -> &[Binding] {
        &self.bindings
    }

    pub fn label_for(&self, action: &str) -> Option<String> {
        self.bindings
            .iter()
            .find(|b| b.action == action)
            .map(|b| b.chord.label())
    }

    /// All bindings in a category, for the shortcuts help window.
    pub fn by_category(&self, category: &str) -> Vec<&Binding> {
        self.bindings
            .iter()
            .filter(|b| b.category == category)
            .collect()
    }
}

impl Default for ShortcutMap {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn register_and_conflict() {
        let mut m = ShortcutMap::new();
        assert!(m.register("save", "Save document", KeyChord::ctrl("S"), "File"));
        assert!(!m.register("save_as", "Save as", KeyChord::ctrl("S"), "File"));
        assert_eq!(m.lookup(&KeyChord::ctrl("S")), Some("save"));
    }
}
