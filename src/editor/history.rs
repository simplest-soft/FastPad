//! Undo/redo and the edit journal used by crash recovery.

use super::{Editor, JournalOp};

impl Editor {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_memory(&self) -> usize {
        self.undo_bytes
    }

    pub fn undo(&mut self) -> bool {
        let Some(t) = self.undo.pop() else { return false };
        self.undo_bytes -= t.bytes();
        let mut min_pos = usize::MAX;
        for c in t.changes.iter().rev() {
            let n = c.inserted.chars().count();
            self.apply_raw(c.pos, n, &c.removed);
            min_pos = min_pos.min(c.pos);
        }
        // changes were applied last-to-first within an edit; undo restores in reverse order.
        let line = self.rope.char_to_line(min_pos.min(self.rope.len_chars()));
        self.mark_dirty(line);
        self.state = t.prev_state;
        self.set_selections_raw(t.before.clone(), true);
        self.redo.push(t);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(t) = self.redo.pop() else { return false };
        let mut min_pos = usize::MAX;
        for c in t.changes.iter() {
            let n = c.removed.chars().count();
            self.apply_raw(c.pos, n, &c.inserted);
            min_pos = min_pos.min(c.pos);
        }
        let line = self.rope.char_to_line(min_pos.min(self.rope.len_chars()));
        self.mark_dirty(line);
        self.state = t.id;
        self.set_selections_raw(t.after.clone(), true);
        self.undo_bytes += t.bytes();
        self.undo.push(t);
        true
    }

    /// Removes and returns the journal of raw changes since the last call.
    pub fn take_journal(&mut self) -> Vec<JournalOp> {
        std::mem::take(&mut self.journal)
    }

    /// True (once) when the content was replaced since the last call, so the next recovery
    /// checkpoint must be a full snapshot.
    pub fn take_snapshot_needed(&mut self) -> bool {
        std::mem::take(&mut self.snapshot_needed)
    }

    pub fn journal_len(&self) -> usize {
        self.journal.len()
    }

    /// Discards the pending journal (after a fresh snapshot was written).
    pub fn clear_journal(&mut self) {
        self.journal.clear();
        self.snapshot_needed = false;
    }
}
