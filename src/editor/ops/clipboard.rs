//! Whole-line copy, cut and paste when nothing is selected.

use crate::editor::{After, EditKind, Editor};
use std::ops::Range;

impl Editor {
    /// Range copied/cut by Ctrl+C/Ctrl+X when nothing is selected: the whole line(s).
    pub fn caret_line_ranges(&self) -> Vec<Range<usize>> {
        let mut v: Vec<Range<usize>> = Vec::new();
        for s in self.selections() {
            let l = self.line_of(s.head);
            let r = self.line_start(l)..self.line_full_end(l);
            if v.last().is_none_or(|last| last.start != r.start) {
                v.push(r);
            }
        }
        v
    }

    /// Text of the whole caret lines, each ending with a line break.
    pub fn caret_lines_text(&self) -> String {
        let eol = self.first_line_ending().unwrap_or("\r\n");
        let mut out = String::new();
        for r in self.caret_line_ranges() {
            let t: String = self.rope.slice(r).to_string();
            out.push_str(&t);
            if !t.ends_with('\n') && !t.ends_with('\r') {
                out.push_str(eol);
            }
        }
        out
    }

    /// Cuts the whole caret lines.
    pub fn delete_caret_lines(&mut self) {
        let edits = self.caret_line_ranges().into_iter().map(|r| (r, String::new())).collect();
        self.edit(EditKind::Other, edits, After::CaretAtEnd);
    }

    /// Pastes text. `whole_line` pastes above the caret line (text copied without a
    /// selection). With one clipboard line per caret, each caret gets its own line.
    pub fn paste(&mut self, text: &str, whole_line: bool) {
        let n = self.selections().len();
        if whole_line && !self.has_selection() {
            let edits: Vec<(Range<usize>, String)> = self
                .selections()
                .iter()
                .map(|s| {
                    let p = self.line_start(self.line_of(s.head));
                    (p..p, text.to_string())
                })
                .collect();
            let mut edits = edits;
            edits.dedup_by_key(|e| e.0.start);
            // Mapping moves every caret after the inserted line.
            self.edit(EditKind::Other, edits, After::Map);
            return;
        }
        let lines: Vec<&str> = split_lines(text);
        if n > 1 && lines.len() == n {
            let lines: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
            self.replace_selections(EditKind::Other, |i, _| lines[i].clone());
        } else {
            self.replace_selections(EditKind::Other, |_, _| text.to_string());
        }
    }
}

/// Splits text into lines without their endings (a trailing line break adds no empty line).
pub fn split_lines(text: &str) -> Vec<&str> {
    let mut v = Vec::new();
    let mut start = 0;
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\n' || b[i] == b'\r' {
            v.push(&text[start..i]);
            if b[i] == b'\r' && i + 1 < b.len() && b[i + 1] == b'\n' {
                i += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    if start < text.len() {
        v.push(&text[start..]);
    }
    v
}
