// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Editor history: a bounded undo/redo stack with a redo baseline.

/// Undo/redo history for one editor document.
///
/// Entries equal to the current state are skipped, and a redo stack survives
/// a push while the editor still sits on the redo baseline, so re-saving an
/// unchanged document does not discard redoable work.
#[derive(Clone, Debug)]
pub struct History<T> {
    past: Vec<T>,
    future: Vec<T>,
    redo_base: Option<T>,
    max_entries: usize,
}

impl<T: PartialEq + Clone> History<T> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
            redo_base: None,
            max_entries,
        }
    }

    pub fn push(&mut self, entry: T) {
        if self.past.last() == Some(&entry) {
            return;
        }
        let sitting_at_redo_base =
            !self.future.is_empty() && self.redo_base.as_ref() == Some(&entry);
        self.past.push(entry);
        if self.past.len() > self.max_entries {
            self.past.remove(0);
        }
        if !sitting_at_redo_base {
            self.future.clear();
            self.redo_base = None;
        }
    }

    /// Returns the state to restore, or None when there is nothing to undo.
    pub fn undo(&mut self, current: &T) -> Option<T> {
        let index = self.past.iter().rposition(|entry| entry != current)?;
        let entry = self.past.remove(index);
        self.past.truncate(index);
        self.future.push(current.clone());
        if self.future.len() > self.max_entries {
            self.future.remove(0);
        }
        self.redo_base = Some(entry.clone());
        Some(entry)
    }

    /// Returns the state to restore, or None when redo is unavailable or the
    /// document moved off the redo baseline.
    pub fn redo(&mut self, current: &T) -> Option<T> {
        if self.future.is_empty() {
            return None;
        }
        if self.redo_base.as_ref() != Some(current) {
            self.future.clear();
            self.redo_base = None;
            return None;
        }
        let index = self.future.iter().rposition(|entry| entry != current)?;
        let entry = self.future.remove(index);
        self.future.truncate(index);
        self.past.push(current.clone());
        if self.past.len() > self.max_entries {
            self.past.remove(0);
        }
        self.redo_base = Some(entry.clone());
        Some(entry)
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_round_trip() {
        let mut history = History::new(2);
        history.push("a");
        history.push("b");
        assert_eq!(history.undo(&"c"), Some("b"));
        assert_eq!(history.undo(&"b"), Some("a"));
        assert_eq!(history.undo(&"a"), None);
        assert_eq!(history.redo(&"a"), Some("b"));
        assert_eq!(history.redo(&"b"), Some("c"));
        assert_eq!(history.redo(&"c"), None);
    }

    #[test]
    fn push_keeps_redo_only_on_the_baseline_and_caps_entries() {
        let mut history = History::new(2);
        history.push("a");
        history.push("b");
        assert_eq!(history.undo(&"c"), Some("b"));
        history.push("b");
        assert!(history.can_redo());
        history.push("d");
        assert!(!history.can_redo());
        history.push("e");
        history.push("f");
        assert_eq!(history.undo(&"g"), Some("f"));
    }

    #[test]
    fn duplicate_entries_are_skipped() {
        let mut history = History::new(4);
        history.push("a");
        history.push("a");
        assert_eq!(history.undo(&"b"), Some("a"));
        assert!(!history.can_undo());
    }
}
