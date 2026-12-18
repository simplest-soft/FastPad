//! Line helpers: line starts and ends, columns, line endings, and mapping positions over edits.

use super::{After, Editor, Selection};

use ropey::Rope;
use std::ops::Range;

impl Editor {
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

/// Edits clamped to the text, sorted, without overlaps (the first one is kept) and without
/// empty ones.
pub(super) fn normalize_edits(mut edits: Vec<(Range<usize>, String)>, max: usize) -> Vec<(Range<usize>, String)> {
    for e in edits.iter_mut() {
        e.0.end = e.0.end.min(max);
        e.0.start = e.0.start.min(e.0.end);
    }
    edits.sort_by_key(|e| (e.0.start, e.0.end));
    let mut clean: Vec<(Range<usize>, String)> = Vec::with_capacity(edits.len());
    for e in edits {
        if clean.last().is_some_and(|last| e.0.start < last.0.end) {
            continue;
        }
        clean.push(e);
    }
    clean.retain(|e| !(e.0.is_empty() && e.1.is_empty()));
    clean
}

/// The selections after sorted edits, in post-edit coordinates.
pub(super) fn selections_after(after: After, edits: &[(Range<usize>, String)], before: &[Selection]) -> Vec<Selection> {
    let mut delta: isize = 0;
    let mut inserted = Vec::with_capacity(edits.len());
    for (r, text) in edits {
        let n = text.chars().count();
        let start = (r.start as isize + delta) as usize;
        inserted.push(start..start + n);
        delta += n as isize - r.len() as isize;
    }
    match after {
        After::CaretAtEnd => inserted.iter().map(|r| Selection::caret(r.end)).collect(),
        After::SelectInserted => inserted.iter().map(|r| Selection::new(r.start, r.end)).collect(),
        After::Map => before.iter().map(|s| Selection::new(map_pos(s.anchor, edits), map_pos(s.head, edits))).collect(),
        After::Explicit(v) => v,
    }
}
