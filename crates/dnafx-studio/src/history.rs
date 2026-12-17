//! Undo/redo of whole-preset snapshots.

const LIMIT: usize = 200;

/// What an edit touched: (block, param slot). Consecutive edits with the same key, like one knob
/// drag, merge into one undo step.
pub type Key = (usize, usize);

pub struct History<T> {
    undo: Vec<T>,
    redo: Vec<T>,
    last: Option<Key>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            last: None,
        }
    }
}

impl<T: Clone> History<T> {
    /// Call before applying an edit, with the state it starts from.
    pub fn record(&mut self, key: Option<Key>, before: &T) {
        if key.is_none() || key != self.last {
            if self.undo.len() == LIMIT {
                self.undo.remove(0);
            }
            self.undo.push(before.clone());
        }
        self.redo.clear();
        self.last = key;
    }

    /// The next edit starts a new step even with the same key (a new knob drag).
    pub fn split(&mut self) {
        self.last = None;
    }

    pub fn undo(&mut self, current: &T) -> Option<T> {
        let previous = self.undo.pop()?;
        self.redo.push(current.clone());
        self.last = None;
        Some(previous)
    }

    pub fn redo(&mut self, current: &T) -> Option<T> {
        let next = self.redo.pop()?;
        self.undo.push(current.clone());
        self.last = None;
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_merges_and_undo_redo_walks_back_and_forth() {
        let mut h = History::default();
        let mut v = 0;
        for next in [1, 2, 3] {
            h.record(Some((2, 0)), &v);
            v = next;
        }
        h.record(Some((2, 1)), &v);
        v = 10;
        assert_eq!(h.undo(&v), Some(3));
        assert_eq!(h.undo(&3), Some(0));
        assert_eq!(h.undo(&0), None);
        assert_eq!(h.redo(&0), Some(3));
        assert_eq!(h.redo(&3), Some(10));
        assert!(!h.can_redo());
    }

    #[test]
    fn split_and_new_edit_behaviour() {
        let mut h = History::default();
        h.record(Some((0, 0)), &0);
        h.split();
        h.record(Some((0, 0)), &1);
        assert_eq!(h.undo(&2), Some(1));
        h.record(None, &1);
        assert!(!h.can_redo(), "a new edit drops the redo stack");
    }
}
