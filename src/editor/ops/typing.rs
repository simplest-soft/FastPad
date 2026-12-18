//! Typing: newline with indentation, backspace, delete, Tab.

use crate::editor::movement::{advance_col, next_grapheme, next_word, prev_grapheme, prev_word};
use crate::editor::{After, EditKind, Editor};
use std::ops::Range;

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
}
