//! Editor core: a rope buffer with multiple selections, operation-based undo/redo and an edit
//! journal used by crash recovery. All offsets are char indices into the rope.

mod history;
mod lines;
mod selection;

pub use lines::{line_end, map_pos};
use lines::{normalize_edits, selections_after};

pub mod movement;
pub mod ops;

use ropey::Rope;
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::Arc;

/// Typing within this many milliseconds is coalesced into one undo step.
pub const COALESCE_MS: u64 = 1500;
/// Default upper bound for the memory held by the undo history.
pub const DEFAULT_UNDO_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
}

impl Selection {
    pub fn caret(pos: usize) -> Self {
        Selection { anchor: pos, head: pos }
    }
    pub fn new(anchor: usize, head: usize) -> Self {
        Selection { anchor, head }
    }
    pub fn start(&self) -> usize {
        self.anchor.min(self.head)
    }
    pub fn end(&self) -> usize {
        self.anchor.max(self.head)
    }
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }
    pub fn range(&self) -> Range<usize> {
        self.start()..self.end()
    }
    pub fn len(&self) -> usize {
        self.end() - self.start()
    }
}

/// What kind of edit produced a transaction (for undo coalescing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Backspace,
    Delete,
    Other,
}

/// A single change applied at `pos`: `removed` was replaced by `inserted`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub pos: usize,
    pub removed: String,
    pub inserted: String,
}

#[derive(Clone, Debug)]
struct Transaction {
    /// Changes in application order (each in the coordinates of the document at that moment).
    changes: Vec<Change>,
    before: Vec<Selection>,
    after: Vec<Selection>,
    kind: EditKind,
    time: u64,
    id: u64,
    prev_state: u64,
}

impl Transaction {
    fn bytes(&self) -> usize {
        self.changes.iter().map(|c| c.removed.len() + c.inserted.len() + 48).sum::<usize>() + (self.before.len() + self.after.len()) * 16 + 96
    }
}

/// One journal record: at char `pos`, delete `del` chars then insert `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalOp {
    pub pos: usize,
    pub del: usize,
    pub text: String,
}

/// Where to place selections after an edit.
#[derive(Clone, Debug)]
pub enum After {
    /// A caret at the end of each inserted text (one per edit).
    CaretAtEnd,
    /// Select each inserted text.
    SelectInserted,
    /// Map the current selections through the edit.
    Map,
    /// Use these selections (in post-edit coordinates).
    Explicit(Vec<Selection>),
}

pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

fn system_clock() -> Clock {
    let start = std::time::Instant::now();
    Arc::new(move || start.elapsed().as_millis() as u64)
}

pub struct Editor {
    pub rope: Rope,
    sels: Vec<Selection>,
    primary: usize,
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    undo_bytes: usize,
    pub undo_limit: usize,
    sealed: bool,
    clock: Clock,
    journal: Vec<JournalOp>,
    /// The whole content was replaced: recovery needs a snapshot, not journal records.
    snapshot_needed: bool,
    next_id: u64,
    state: u64,
    /// Lowest line touched since the last call to `take_dirty_line`.
    dirty_line: Option<usize>,
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub auto_indent: bool,
    /// Incremented on every content change.
    pub version: u64,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

impl Editor {
    pub fn new() -> Self {
        Self::from_rope(Rope::new())
    }

    pub fn from_text(text: &str) -> Self {
        Self::from_rope(Rope::from_str(text))
    }

    pub fn from_rope(rope: Rope) -> Self {
        Editor {
            rope,
            sels: vec![Selection::caret(0)],
            primary: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_bytes: 0,
            undo_limit: DEFAULT_UNDO_LIMIT,
            sealed: true,
            clock: system_clock(),
            journal: Vec::new(),
            snapshot_needed: false,
            next_id: 1,
            state: 0,
            dirty_line: None,
            tab_width: 4,
            insert_spaces: true,
            auto_indent: true,
            version: 0,
        }
    }

    /// Replaces the clock used for undo coalescing (tests).
    pub fn set_clock(&mut self, clock: Clock) {
        self.clock = clock;
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Identifies the current content state; equal ids mean equal content (for dirty tracking).
    pub fn state_id(&self) -> u64 {
        self.state
    }

    /// Replaces the whole content without recording undo (used when loading or reloading).
    pub fn reset(&mut self, rope: Rope) {
        // No journal record (that would copy the whole text): the next checkpoint snapshots.
        self.journal.clear();
        self.snapshot_needed = true;
        self.rope = rope;
        self.sels = vec![Selection::caret(0)];
        self.primary = 0;
        self.undo.clear();
        self.redo.clear();
        self.undo_bytes = 0;
        self.sealed = true;
        self.state = self.next_id;
        self.next_id += 1;
        self.dirty_line = Some(0);
        self.version += 1;
    }

    /// Replaces the content as one undoable edit, mapping carets by line where possible.
    pub fn replace_all_undoable(&mut self, text: &str) {
        let len = self.rope.len_chars();
        let sels: Vec<Selection> = self.sels.clone();
        self.edit(EditKind::Other, vec![(0..len, text.to_string())], After::Explicit(vec![Selection::caret(0)]));
        let max = self.rope.len_chars();
        let mapped = sels.into_iter().map(|s| Selection::new(s.anchor.min(max), s.head.min(max))).collect();
        self.set_selections_raw(mapped, false);
    }

    // ----- edits -----

    /// Applies non-overlapping edits given in current coordinates (any order).
    pub fn edit(&mut self, kind: EditKind, edits: Vec<(Range<usize>, String)>, after: After) {
        let edits = normalize_edits(edits, self.rope.len_chars());
        if edits.is_empty() {
            if let After::Explicit(s) = after {
                self.set_selections(s);
            }
            return;
        }
        let before = self.sels.clone();
        let new_sels = selections_after(after, &edits, &before);
        let changes = self.apply_edits(edits);
        self.redo.clear();
        let now = (self.clock)();
        self.select_after_edit(new_sels, before.len());
        self.record_undo(kind, changes, before, now);
        self.sealed = kind == EditKind::Other;
        self.enforce_undo_limit();
    }

    /// Applies sorted edits from last to first, so earlier offsets stay valid; returns the
    /// changes for undo.
    fn apply_edits(&mut self, edits: Vec<(Range<usize>, String)>) -> Vec<Change> {
        let mut changes = Vec::with_capacity(edits.len());
        let first_line = self.rope.char_to_line(edits[0].0.start);
        for (r, text) in edits.into_iter().rev() {
            let removed = self.rope.slice(r.clone()).to_string();
            self.apply_raw(r.start, r.len(), &text);
            changes.push(Change { pos: r.start, removed, inserted: text });
        }
        self.mark_dirty(first_line);
        changes
    }

    /// Sets the selections after an edit, keeping the primary one when their number did not
    /// change.
    fn select_after_edit(&mut self, sels: Vec<Selection>, count_before: usize) {
        let primary_before = self.primary;
        self.set_selections_raw(sels, false);
        if self.primary == 0 && primary_before < self.sels.len() && self.sels.len() == count_before {
            self.primary = primary_before;
        }
    }

    /// Adds the changes to the last undo step when they continue it (same kind of typing,
    /// soon after, nothing in between), otherwise starts a new step.
    fn record_undo(&mut self, kind: EditKind, changes: Vec<Change>, before: Vec<Selection>, now: u64) {
        let coalesce =
            !self.sealed && kind != EditKind::Other && self.undo.last().is_some_and(|t| t.kind == kind && now.saturating_sub(t.time) < COALESCE_MS && t.id == self.state);
        if coalesce {
            let t = self.undo.last_mut().unwrap();
            let old = t.bytes();
            t.changes.extend(changes);
            t.after = self.sels.clone();
            t.time = now;
            let new = t.bytes();
            self.undo_bytes = self.undo_bytes + new - old;
        } else {
            let id = self.next_id;
            self.next_id += 1;
            let t = Transaction { changes, before, after: self.sels.clone(), kind, time: now, id, prev_state: self.state };
            self.undo_bytes += t.bytes();
            self.undo.push(t);
            self.state = id;
        }
    }

    fn enforce_undo_limit(&mut self) {
        while self.undo_bytes > self.undo_limit && self.undo.len() > 1 {
            let t = self.undo.remove(0);
            self.undo_bytes -= t.bytes();
        }
    }

    fn apply_raw(&mut self, pos: usize, del: usize, text: &str) {
        if del > 0 {
            self.rope.remove(pos..pos + del);
        }
        if !text.is_empty() {
            self.rope.insert(pos, text);
        }
        self.journal.push(JournalOp { pos, del, text: text.to_string() });
        self.version += 1;
    }

    fn mark_dirty(&mut self, line: usize) {
        self.dirty_line = Some(self.dirty_line.map_or(line, |l| l.min(line)));
    }

    /// Returns the lowest line changed since the last call (for highlighter invalidation).
    pub fn take_dirty_line(&mut self) -> Option<usize> {
        self.dirty_line.take()
    }

    /// Replaces each selection with the text produced by `f` (typing, paste, ...).
    pub fn replace_selections<F: FnMut(usize, &Selection) -> String>(&mut self, kind: EditKind, mut f: F) {
        let edits: Vec<(Range<usize>, String)> = self.sels.clone().iter().enumerate().map(|(i, s)| (s.range(), f(i, s))).collect();
        self.edit(kind, edits, After::CaretAtEnd);
    }

    /// Inserts text at every selection (replacing selected text).
    pub fn insert(&mut self, text: &str) {
        let kind = if text.chars().count() == 1 && !text.contains(['\n', '\r']) { EditKind::Typing } else { EditKind::Other };
        // Word boundaries break typing groups, like most editors.
        if kind == EditKind::Typing && text == " " {
            self.sealed = true;
        }
        self.replace_selections(kind, |_, _| text.to_string());
    }

    /// Selected text of every selection, joined with `sep`.
    pub fn selected_text(&self, sep: &str) -> String {
        let parts: Vec<String> = self.sels.iter().filter(|s| !s.is_empty()).map(|s| self.rope.slice(s.range()).to_string()).collect();
        parts.join(sep)
    }

    pub fn has_selection(&self) -> bool {
        self.sels.iter().any(|s| !s.is_empty())
    }
}
