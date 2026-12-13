//! Editor core: a rope buffer with multiple selections, operation-based undo/redo and an edit
//! journal used by crash recovery. All offsets are char indices into the rope.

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

    // ----- selections -----

    pub fn selections(&self) -> &[Selection] {
        &self.sels
    }

    pub fn primary_index(&self) -> usize {
        self.primary
    }

    pub fn primary(&self) -> Selection {
        self.sels[self.primary]
    }

    /// Sets the selections (clamped, sorted and merged). The last one becomes primary unless
    /// `primary` is given. Seals the current undo group.
    pub fn set_selections(&mut self, sels: Vec<Selection>) {
        self.set_selections_raw(sels, true);
    }

    pub fn set_selections_with_primary(&mut self, sels: Vec<Selection>, primary: usize) {
        let p = sels.get(primary).copied();
        self.set_selections_raw(sels, true);
        if let Some(p) = p {
            let p = Selection::new(p.anchor.min(self.len_chars()), p.head.min(self.len_chars()));
            // The (possibly merged) selection that contains the requested primary.
            self.primary = self.sels.iter().position(|s| s.start() <= p.start() && p.end() <= s.end()).unwrap_or(self.primary);
        }
    }

    fn set_selections_raw(&mut self, sels: Vec<Selection>, seal: bool) {
        let max = self.rope.len_chars();
        let mut v: Vec<Selection> =
            if sels.is_empty() { vec![Selection::caret(0)] } else { sels.into_iter().map(|s| Selection::new(s.anchor.min(max), s.head.min(max))).collect() };
        let last = *v.last().unwrap();
        v.sort_by_key(|s| (s.start(), s.end()));
        let mut merged: Vec<Selection> = Vec::with_capacity(v.len());
        for s in v {
            if let Some(m) = merged.last_mut() {
                let overlap =
                    s.start() < m.end() || (s.start() == m.end() && (s.is_empty() || m.is_empty()) && s.start() == m.start()) || (s.start() == m.start() && s.end() == m.end());
                if overlap {
                    let start = m.start().min(s.start());
                    let end = m.end().max(s.end());
                    let forward = m.head >= m.anchor;
                    *m = if forward { Selection::new(start, end) } else { Selection::new(end, start) };
                    continue;
                }
            }
            merged.push(s);
        }
        self.primary = merged.iter().position(|s| s.start() <= last.start() && last.end() <= s.end()).unwrap_or(merged.len() - 1);
        self.sels = merged;
        if seal {
            self.sealed = true;
        }
    }

    pub fn set_caret(&mut self, pos: usize) {
        self.set_selections(vec![Selection::caret(pos)]);
    }

    /// Adds a selection (multi-caret) and makes it primary.
    pub fn add_selection(&mut self, sel: Selection) {
        let mut v = self.sels.clone();
        v.push(sel);
        self.set_selections(v);
    }

    /// Breaks the current undo group so the next edit starts a new one.
    pub fn seal_undo(&mut self) {
        self.sealed = true;
    }

    // ----- edits -----

    /// Applies non-overlapping edits given in current coordinates (any order).
    pub fn edit(&mut self, kind: EditKind, mut edits: Vec<(Range<usize>, String)>, after: After) {
        let max = self.rope.len_chars();
        for e in edits.iter_mut() {
            e.0.end = e.0.end.min(max);
            e.0.start = e.0.start.min(e.0.end);
        }
        edits.sort_by_key(|e| (e.0.start, e.0.end));
        // Drop overlaps (keep the first).
        let mut clean: Vec<(Range<usize>, String)> = Vec::with_capacity(edits.len());
        for e in edits {
            if let Some(last) = clean.last()
                && e.0.start < last.0.end
            {
                continue;
            }
            clean.push(e);
        }
        let edits: Vec<(Range<usize>, String)> = clean.into_iter().filter(|e| !(e.0.is_empty() && e.1.is_empty())).collect();
        if edits.is_empty() {
            if let After::Explicit(s) = after {
                self.set_selections(s);
            }
            return;
        }
        let before = self.sels.clone();
        // New selections, computed in post-edit coordinates.
        let mut delta: isize = 0;
        let mut inserted_ranges = Vec::with_capacity(edits.len());
        for (r, text) in &edits {
            let n = text.chars().count();
            let start = (r.start as isize + delta) as usize;
            inserted_ranges.push(start..start + n);
            delta += n as isize - r.len() as isize;
        }
        let new_sels: Vec<Selection> = match after {
            After::CaretAtEnd => inserted_ranges.iter().map(|r| Selection::caret(r.end)).collect(),
            After::SelectInserted => inserted_ranges.iter().map(|r| Selection::new(r.start, r.end)).collect(),
            After::Map => before.iter().map(|s| Selection::new(map_pos(s.anchor, &edits), map_pos(s.head, &edits))).collect(),
            After::Explicit(v) => v,
        };
        // Apply from last to first so earlier offsets stay valid.
        let mut changes = Vec::with_capacity(edits.len());
        let first_line = self.rope.char_to_line(edits[0].0.start);
        for (r, text) in edits.into_iter().rev() {
            let removed = self.rope.slice(r.clone()).to_string();
            self.apply_raw(r.start, r.len(), &text);
            changes.push(Change { pos: r.start, removed, inserted: text });
        }
        self.mark_dirty(first_line);
        self.redo.clear();
        let now = (self.clock)();
        let primary_before = self.primary;
        self.set_selections_raw(new_sels, false);
        if self.primary == 0 && primary_before < self.sels.len() && self.sels.len() == before.len() {
            self.primary = primary_before;
        }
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
        self.sealed = kind == EditKind::Other;
        self.enforce_undo_limit();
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

    // ----- line helpers -----

    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    pub fn line_of(&self, pos: usize) -> usize {
        self.rope.char_to_line(pos.min(self.rope.len_chars()))
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line.min(self.rope.len_lines()))
    }

    /// End of the line's content, before its line ending.
    pub fn line_end(&self, line: usize) -> usize {
        line_end(&self.rope, line)
    }

    /// Start of the next line (after the line ending), or the document end.
    pub fn line_full_end(&self, line: usize) -> usize {
        if line + 1 >= self.rope.len_lines() { self.rope.len_chars() } else { self.rope.line_to_char(line + 1) }
    }

    pub fn line_text(&self, line: usize) -> String {
        let s = self.line_start(line);
        let e = self.line_end(line);
        self.rope.slice(s..e).to_string()
    }

    /// Column (in chars) of `pos` within its line.
    pub fn column(&self, pos: usize) -> usize {
        pos - self.line_start(self.line_of(pos))
    }

    /// Line ending text of the first line break, if any.
    pub fn first_line_ending(&self) -> Option<&'static str> {
        for line in 0..self.rope.len_lines().min(1000) {
            let e = self.line_end(line);
            let f = self.line_full_end(line);
            if f > e {
                let s = self.rope.slice(e..f);
                return Some(if s.len_chars() == 2 {
                    "\r\n"
                } else if s.char(0) == '\r' {
                    "\r"
                } else {
                    "\n"
                });
            }
        }
        None
    }
}

/// End of the line's content in `rope`, before its line ending.
pub fn line_end(rope: &Rope, line: usize) -> usize {
    if line >= rope.len_lines() {
        return rope.len_chars();
    }
    let start = rope.line_to_char(line);
    let l = rope.line(line);
    let mut n = l.len_chars();
    if n > 0 && l.char(n - 1) == '\n' {
        n -= 1;
        if n > 0 && l.char(n - 1) == '\r' {
            n -= 1;
        }
    } else if n > 0 && l.char(n - 1) == '\r' {
        n -= 1;
    }
    start + n
}

/// Maps a position through sorted, non-overlapping edits (in pre-edit coordinates).
pub fn map_pos(pos: usize, edits: &[(Range<usize>, String)]) -> usize {
    let mut delta: isize = 0;
    for (r, text) in edits {
        let n = text.chars().count() as isize;
        if pos < r.start || (pos == r.start && !r.is_empty()) {
            break;
        }
        if pos <= r.end {
            return (r.start as isize + delta + n) as usize;
        }
        delta += n - r.len() as isize;
    }
    (pos as isize + delta) as usize
}
