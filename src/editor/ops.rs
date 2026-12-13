//! Editing operations: newline/indent, deletion, line operations, case and whitespace.

use super::movement::{advance_col, next_grapheme, next_word, prev_grapheme, prev_word};
use super::{After, EditKind, Editor, Selection};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseKind {
    Upper,
    Lower,
    Title,
}

impl Editor {
    /// Text used for one level of indentation.
    pub fn indent_unit(&self) -> String {
        if self.insert_spaces { " ".repeat(self.tab_width.max(1)) } else { "\t".to_string() }
    }

    /// Inclusive line blocks covered by the selections, merged and sorted.
    pub fn selected_line_blocks(&self) -> Vec<(usize, usize)> {
        let mut blocks: Vec<(usize, usize)> = Vec::new();
        for s in self.selections() {
            let l0 = self.line_of(s.start());
            let mut l1 = self.line_of(s.end());
            if l1 > l0 && s.end() == self.line_start(l1) {
                l1 -= 1;
            }
            if let Some(last) = blocks.last_mut()
                && l0 <= last.1 + 1
            {
                last.1 = last.1.max(l1);
                continue;
            }
            blocks.push((l0, l1));
        }
        blocks
    }

    /// Inserts a line break with the current line's indentation (auto-indent).
    pub fn newline(&mut self, eol: &str) {
        let auto = self.auto_indent;
        let rope = self.rope.clone();
        self.replace_selections(EditKind::Other, |_, s| {
            let mut text = eol.to_string();
            if auto {
                let line = rope.char_to_line(s.start());
                let start = rope.line_to_char(line);
                for c in rope.slice(start..s.start()).chars() {
                    if c == ' ' || c == '\t' {
                        text.push(c);
                    } else {
                        break;
                    }
                }
            }
            text
        });
    }

    /// Backspace: deletes the selection or the previous grapheme. In leading spaces, deletes
    /// back to the previous indentation stop.
    pub fn backspace(&mut self) {
        let tw = self.tab_width.max(1);
        let spaces = self.insert_spaces;
        let edits: Vec<(Range<usize>, String)> = self
            .selections()
            .iter()
            .map(|s| {
                if !s.is_empty() {
                    return (s.range(), String::new());
                }
                let h = s.head;
                let line = self.line_of(h);
                let ls = self.line_start(line);
                if spaces && h > ls {
                    let before: String = self.rope.slice(ls..h).to_string();
                    if !before.is_empty() && before.chars().all(|c| c == ' ') {
                        let n = before.len();
                        let back = if n.is_multiple_of(tw) { tw } else { n % tw };
                        return (h - back..h, String::new());
                    }
                }
                (prev_grapheme(&self.rope, h)..h, String::new())
            })
            .collect();
        self.edit(EditKind::Backspace, edits, After::CaretAtEnd);
    }

    /// Delete: deletes the selection or the next grapheme.
    pub fn delete_forward(&mut self) {
        let edits: Vec<(Range<usize>, String)> =
            self.selections().iter().map(|s| if s.is_empty() { (s.head..next_grapheme(&self.rope, s.head), String::new()) } else { (s.range(), String::new()) }).collect();
        self.edit(EditKind::Delete, edits, After::CaretAtEnd);
    }

    /// Ctrl+Backspace / Ctrl+Delete.
    pub fn delete_word(&mut self, forward: bool) {
        let edits: Vec<(Range<usize>, String)> = self
            .selections()
            .iter()
            .map(|s| {
                if !s.is_empty() {
                    (s.range(), String::new())
                } else if forward {
                    (s.head..next_word(&self.rope, s.head), String::new())
                } else {
                    (prev_word(&self.rope, s.head)..s.head, String::new())
                }
            })
            .collect();
        self.edit(EditKind::Other, edits, After::CaretAtEnd);
    }

    /// Tab key: indents selected lines, or inserts a tab / spaces to the next tab stop.
    pub fn tab(&mut self) {
        let multi_line = self.selections().iter().any(|s| self.line_of(s.start()) != self.line_of(s.end()));
        if multi_line {
            self.indent_lines();
            return;
        }
        let tw = self.tab_width.max(1);
        let spaces = self.insert_spaces;
        let rope = self.rope.clone();
        self.replace_selections(EditKind::Other, |_, s| {
            if spaces {
                let line = rope.char_to_line(s.start());
                let ls = rope.line_to_char(line);
                let mut col = 0;
                for c in rope.slice(ls..s.start()).chars() {
                    col = advance_col(col, c, tw);
                }
                " ".repeat(tw - col % tw)
            } else {
                "\t".to_string()
            }
        });
    }

    /// Adds one indentation level to every selected line.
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

    /// Converts the case of each selection (or the word under each caret).
    pub fn convert_case(&mut self, kind: CaseKind) {
        let sels: Vec<Selection> = self
            .selections()
            .iter()
            .map(|s| {
                if s.is_empty() {
                    let (a, b) = super::movement::word_at(&self.rope, s.head);
                    Selection::new(a, b)
                } else {
                    *s
                }
            })
            .collect();
        let edits: Vec<(Range<usize>, String)> = sels
            .iter()
            .map(|s| {
                let t: String = self.rope.slice(s.range()).to_string();
                (s.range(), convert_case_str(&t, kind))
            })
            .collect();
        // Case mapping can change lengths (e.g. "ß" -> "SS"); select the results.
        let had_sel = self.has_selection();
        self.edit(EditKind::Other, edits, if had_sel { After::SelectInserted } else { After::Map });
    }

    /// Removes trailing spaces and tabs from every line (or the selected lines).
    pub fn trim_trailing_whitespace(&mut self) {
        let lines: Vec<usize> = if self.has_selection() { self.selected_line_blocks().into_iter().flat_map(|(a, b)| a..=b).collect() } else { (0..self.line_count()).collect() };
        let mut edits = Vec::new();
        for line in lines {
            let s = self.line_start(line);
            let e = self.line_end(line);
            let mut p = e;
            while p > s && matches!(self.rope.char(p - 1), ' ' | '\t') {
                p -= 1;
            }
            if p < e {
                edits.push((p..e, String::new()));
            }
        }
        self.edit(EditKind::Other, edits, After::Map);
    }

    /// Expands every tab to spaces (keeping columns).
    pub fn tabs_to_spaces(&mut self) {
        let tw = self.tab_width.max(1);
        let mut edits = Vec::new();
        for line in self.target_lines() {
            let s = self.line_start(line);
            let e = self.line_end(line);
            let mut col = 0;
            for (i, c) in self.rope.slice(s..e).chars().enumerate() {
                let next = advance_col(col, c, tw);
                if c == '\t' {
                    edits.push((s + i..s + i + 1, " ".repeat(next - col)));
                }
                col = next;
            }
        }
        self.edit(EditKind::Other, edits, After::Map);
    }

    /// Converts leading spaces to tabs where they fill whole tab stops.
    pub fn spaces_to_tabs(&mut self) {
        let tw = self.tab_width.max(1);
        let mut edits = Vec::new();
        for line in self.target_lines() {
            let s = self.line_start(line);
            let e = self.line_end(line);
            let mut col = 0;
            let mut p = s;
            while p < e && matches!(self.rope.char(p), ' ' | '\t') {
                col = advance_col(col, self.rope.char(p), tw);
                p += 1;
            }
            if p == s {
                continue;
            }
            let lead: String = self.rope.slice(s..p).to_string();
            let wanted = format!("{}{}", "\t".repeat(col / tw), " ".repeat(col % tw));
            if lead != wanted {
                edits.push((s..p, wanted));
            }
        }
        self.edit(EditKind::Other, edits, After::Map);
    }

    fn target_lines(&self) -> Vec<usize> {
        if self.has_selection() { self.selected_line_blocks().into_iter().flat_map(|(a, b)| a..=b).collect() } else { (0..self.line_count()).collect() }
    }

    /// Converts every line ending to `eol`.
    pub fn convert_line_endings(&mut self, eol: &str) {
        let mut edits = Vec::new();
        for line in 0..self.line_count() {
            let e = self.line_end(line);
            let f = self.line_full_end(line);
            if f > e {
                let cur: String = self.rope.slice(e..f).to_string();
                if cur != eol {
                    edits.push((e..f, eol.to_string()));
                }
            }
        }
        self.edit(EditKind::Other, edits, After::Map);
    }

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

pub fn convert_case_str(t: &str, kind: CaseKind) -> String {
    match kind {
        CaseKind::Upper => t.to_uppercase(),
        CaseKind::Lower => t.to_lowercase(),
        CaseKind::Title => {
            let mut out = String::with_capacity(t.len());
            let mut at_start = true;
            for c in t.chars() {
                if c.is_alphanumeric() || c == '\'' {
                    if at_start {
                        out.extend(c.to_uppercase());
                    } else {
                        out.extend(c.to_lowercase());
                    }
                    at_start = false;
                } else {
                    out.push(c);
                    at_start = true;
                }
            }
            out
        }
    }
}
