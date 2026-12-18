//! Line operations: indent, unindent, duplicate, delete, move and join lines.

use crate::editor::{After, EditKind, Editor, Selection};

impl Editor {
    pub fn indent_lines(&mut self) {
        let unit = self.indent_unit();
        let n = unit.chars().count();
        let mut edits = Vec::new();
        for (l0, l1) in self.selected_line_blocks() {
            for line in l0..=l1 {
                if self.line_start(line) == self.line_end(line) && l0 != l1 {
                    continue;
                }
                let p = self.line_start(line);
                edits.push((p..p, unit.clone()));
            }
        }
        let mapped = self
            .selections()
            .iter()
            .map(|s| {
                // A selection starting at column 0 keeps covering the new indentation.
                let shift = |p: usize| {
                    let keep_before = !s.is_empty() && p == s.start();
                    let count = edits.iter().filter(|e| e.0.start < p || (e.0.start == p && !keep_before)).count();
                    p + count * n
                };
                Selection::new(shift(s.anchor), shift(s.head))
            })
            .collect();
        self.edit(EditKind::Other, edits, After::Explicit(mapped));
    }

    /// Removes one indentation level from every selected line (Shift+Tab).
    pub fn unindent_lines(&mut self) {
        let tw = self.tab_width.max(1);
        let mut edits = Vec::new();
        for (l0, l1) in self.selected_line_blocks() {
            for line in l0..=l1 {
                let p = self.line_start(line);
                let end = self.line_end(line);
                let mut q = p;
                if q < end && self.rope.char(q) == '\t' {
                    q += 1;
                } else {
                    while q < end && q - p < tw && self.rope.char(q) == ' ' {
                        q += 1;
                    }
                    if q < end && q - p < tw && self.rope.char(q) == '\t' {
                        q += 1;
                    }
                }
                if q > p {
                    edits.push((p..q, String::new()));
                }
            }
        }
        self.edit(EditKind::Other, edits, After::Map);
    }

    /// Duplicates the selected lines (or the selection itself when it is within one line).
    pub fn duplicate_lines(&mut self) {
        let eol = self.first_line_ending().unwrap_or("\r\n");
        let mut edits = Vec::new();
        let mut new_sels = Vec::new();
        let mut shift = 0usize;
        let blocks = self.selected_line_blocks();
        for (l0, l1) in &blocks {
            let s = self.line_start(*l0);
            let e = self.line_end(*l1);
            let text: String = self.rope.slice(s..e).to_string();
            let n = text.chars().count() + eol.chars().count();
            edits.push((e..e, format!("{eol}{text}")));
            for sel in self.selections() {
                if self.line_of(sel.start()) >= *l0 && self.line_of(sel.start()) <= *l1 {
                    new_sels.push(Selection::new(sel.anchor + shift + n, sel.head + shift + n));
                }
            }
            shift += n;
        }
        self.edit(EditKind::Other, edits, After::Explicit(new_sels));
    }

    /// Deletes the selected lines entirely.
    pub fn delete_lines(&mut self) {
        let mut edits = Vec::new();
        let last = self.line_count() - 1;
        for (l0, l1) in self.selected_line_blocks() {
            if l1 == last && l0 > 0 {
                // Remove the line break before the block instead.
                edits.push((self.line_end(l0 - 1)..self.len_chars(), String::new()));
            } else {
                edits.push((self.line_start(l0)..self.line_full_end(l1), String::new()));
            }
        }
        self.edit(EditKind::Other, edits, After::CaretAtEnd);
    }

    /// Moves the selected lines up (`dir = -1`) or down (`dir = 1`).
    pub fn move_lines(&mut self, dir: isize) {
        let blocks = self.selected_line_blocks();
        let last = self.line_count() - 1;
        if (dir < 0 && blocks.first().is_some_and(|b| b.0 == 0)) || (dir > 0 && blocks.last().is_some_and(|b| b.1 == last)) {
            return;
        }
        let eol = self.first_line_ending().unwrap_or("\r\n");
        let mut edits = Vec::new();
        let mut new_sels = Vec::new();
        for (l0, l1) in blocks {
            let block_text: String = self.rope.slice(self.line_start(l0)..self.line_end(l1)).to_string();
            let (other_line, region) = if dir < 0 { (l0 - 1, self.line_start(l0 - 1)..self.line_end(l1)) } else { (l1 + 1, self.line_start(l0)..self.line_end(l1 + 1)) };
            let other: String = self.line_text(other_line);
            let other_len = other.chars().count() + eol.chars().count();
            let replacement = if dir < 0 { format!("{block_text}{eol}{other}") } else { format!("{other}{eol}{block_text}") };
            for sel in self.selections() {
                let l = self.line_of(sel.start());
                if l >= l0 && l <= l1 {
                    // Line breaks inside the block keep their length; positions shift by the
                    // other line's length.
                    let shift = |p: usize| if dir < 0 { p - other_len } else { p + other_len };
                    new_sels.push(Selection::new(shift(sel.anchor), shift(sel.head)));
                }
            }
            edits.push((region, replacement));
        }
        self.edit(EditKind::Other, edits, After::Explicit(new_sels));
    }

    /// Joins each selected block into one line (a single line joins with the next one).
    pub fn join_lines(&mut self) {
        let mut edits = Vec::new();
        let last = self.line_count() - 1;
        for (l0, l1) in self.selected_line_blocks() {
            let l1 = if l0 == l1 { (l1 + 1).min(last) } else { l1 };
            for line in l0..l1 {
                let e = self.line_end(line);
                let mut ws_start = e;
                while ws_start > self.line_start(line) && matches!(self.rope.char(ws_start - 1), ' ' | '\t') {
                    ws_start -= 1;
                }
                let next = self.line_start(line + 1);
                let next_end = self.line_end(line + 1);
                let mut q = next;
                while q < next_end && matches!(self.rope.char(q), ' ' | '\t') {
                    q += 1;
                }
                let sep = if ws_start == self.line_start(line) || q == next_end { "" } else { " " };
                edits.push((ws_start..q, sep.to_string()));
            }
        }
        self.edit(EditKind::Other, edits, After::Map);
    }
}
