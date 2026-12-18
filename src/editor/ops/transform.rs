//! Text transforms: case, trailing whitespace, tabs and spaces, line endings.

use super::CaseKind;

use crate::editor::movement::advance_col;
use crate::editor::{After, EditKind, Editor, Selection};
use std::ops::Range;

impl Editor {
    pub fn convert_case(&mut self, kind: CaseKind) {
        let sels: Vec<Selection> = self
            .selections()
            .iter()
            .map(|s| {
                if s.is_empty() {
                    let (a, b) = crate::editor::movement::word_at(&self.rope, s.head);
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
