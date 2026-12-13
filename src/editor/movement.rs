//! Grapheme- and word-aware caret movement.

use super::{Editor, Selection, line_end};
use ropey::Rope;

const TAB: char = '\t';

/// True for characters that extend the previous grapheme cluster (combining marks, variation
/// selectors, emoji modifiers, ZWJ, tags). A compact approximation of UAX #29.
pub fn is_extend(c: char) -> bool {
    let u = c as u32;
    matches!(u,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2
        | 0x05C4..=0x05C5 | 0x05C7 | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670
        | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7..=0x06E8 | 0x06EA..=0x06ED
        | 0x0711 | 0x0730..=0x074A | 0x0900..=0x0903 | 0x093A..=0x094F | 0x0951..=0x0957
        | 0x0962..=0x0963 | 0x0981..=0x0983 | 0x09BC..=0x09D7 | 0x0A01..=0x0A03
        | 0x0A3C..=0x0A51 | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E
        | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x200C..=0x200D | 0x20D0..=0x20FF
        | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F
        | 0xE0100..=0xE01EF)
}

fn is_regional(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

/// Position after the grapheme cluster starting at `pos`.
pub fn next_grapheme(rope: &Rope, pos: usize) -> usize {
    let len = rope.len_chars();
    if pos >= len {
        return len;
    }
    let c = rope.char(pos);
    let mut p = pos + 1;
    if c == '\r' {
        if p < len && rope.char(p) == '\n' {
            p += 1;
        }
        return p;
    }
    if c == '\n' {
        return p;
    }
    if is_regional(c) && p < len && is_regional(rope.char(p)) {
        p += 1;
    }
    while p < len {
        let n = rope.char(p);
        if n == '\u{200D}' {
            // ZWJ joins with the following character.
            p += 1;
            if p < len && !matches!(rope.char(p), '\r' | '\n') {
                p += 1;
            }
        } else if is_extend(n) {
            p += 1;
        } else {
            break;
        }
    }
    p
}

/// Start of the grapheme cluster that ends at `pos`.
pub fn prev_grapheme(rope: &Rope, pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    let pos = pos.min(rope.len_chars());
    // Walk back to a safe boundary, then forward.
    let mut start = pos - 1;
    let mut guard = 0;
    while start > 0 && guard < 64 {
        let c = rope.char(start);
        let prev = rope.char(start - 1);
        if is_extend(c) || prev == '\u{200D}' || (c == '\n' && prev == '\r') || is_regional(c) {
            start -= 1;
            guard += 1;
        } else {
            break;
        }
    }
    let mut p = start;
    loop {
        let n = next_grapheme(rope, p);
        if n >= pos || n == p {
            return p;
        }
        p = n;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CharClass {
    Space,
    Newline,
    Word,
    Punct,
}

pub fn char_class(c: char) -> CharClass {
    if c == '\n' || c == '\r' {
        CharClass::Newline
    } else if c.is_whitespace() {
        CharClass::Space
    } else if c.is_alphanumeric() || c == '_' || is_extend(c) {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

pub fn is_word_char(c: char) -> bool {
    char_class(c) == CharClass::Word
}

/// Ctrl+Right: skip the current word or punctuation run, then whitespace.
pub fn next_word(rope: &Rope, pos: usize) -> usize {
    let len = rope.len_chars();
    if pos >= len {
        return len;
    }
    let mut p = pos;
    let first = char_class(rope.char(p));
    if first == CharClass::Newline {
        return next_grapheme(rope, p);
    }
    if first != CharClass::Space {
        while p < len && char_class(rope.char(p)) == first {
            p += 1;
        }
    }
    while p < len && char_class(rope.char(p)) == CharClass::Space {
        p += 1;
    }
    p
}

/// Ctrl+Left: skip whitespace backwards, then a word or punctuation run.
pub fn prev_word(rope: &Rope, pos: usize) -> usize {
    let mut p = pos.min(rope.len_chars());
    if p == 0 {
        return 0;
    }
    while p > 0 && char_class(rope.char(p - 1)) == CharClass::Space {
        p -= 1;
    }
    if p == 0 {
        return 0;
    }
    let cls = char_class(rope.char(p - 1));
    if cls == CharClass::Newline {
        return if p == pos { prev_grapheme(rope, p) } else { p };
    }
    while p > 0 && char_class(rope.char(p - 1)) == cls {
        p -= 1;
    }
    p
}

/// The word (or punctuation run) around `pos` for double-click selection.
pub fn word_at(rope: &Rope, pos: usize) -> (usize, usize) {
    let len = rope.len_chars();
    if len == 0 {
        return (0, 0);
    }
    let probe =
        if pos >= len || (pos > 0 && char_class(rope.char(pos)) != CharClass::Word && char_class(rope.char(pos - 1)) == CharClass::Word) { pos.saturating_sub(1) } else { pos };
    let cls = char_class(rope.char(probe));
    if cls == CharClass::Newline {
        return (pos, pos);
    }
    let mut s = probe;
    while s > 0 && char_class(rope.char(s - 1)) == cls {
        s -= 1;
    }
    let mut e = probe;
    while e < len && char_class(rope.char(e)) == cls {
        e += 1;
    }
    (s, e)
}

/// Display column of `pos` (tabs expanded to `tab_width`).
pub fn display_col(rope: &Rope, pos: usize, tab_width: usize) -> usize {
    let line = rope.char_to_line(pos);
    let start = rope.line_to_char(line);
    let mut col = 0;
    for c in rope.slice(start..pos).chars() {
        col = advance_col(col, c, tab_width);
    }
    col
}

pub fn advance_col(col: usize, c: char, tab_width: usize) -> usize {
    if c == '\t' {
        let tw = tab_width.max(1);
        (col / tw + 1) * tw
    } else {
        col + 1
    }
}

/// Position on `line` nearest to display column `goal`.
pub fn pos_at_display_col(rope: &Rope, line: usize, goal: usize, tab_width: usize) -> usize {
    let start = rope.line_to_char(line);
    let end = line_end(rope, line);
    let mut col = 0;
    let mut p = start;
    while p < end {
        let n = next_grapheme(rope, p).min(end);
        let c = rope.char(p);
        let next_col = advance_col(col, c, tab_width);
        if next_col > goal {
            return if c == TAB && goal * 2 >= col + next_col { n } else { p };
        }
        col = next_col;
        p = n;
    }
    end
}

/// First non-whitespace position of the line containing `pos`.
pub fn smart_home(ed: &Editor, pos: usize) -> usize {
    let line = ed.line_of(pos);
    let start = ed.line_start(line);
    let end = ed.line_end(line);
    let mut p = start;
    while p < end && matches!(ed.rope.char(p), ' ' | '\t') {
        p += 1;
    }
    if pos == p { start } else { p }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    DocStart,
    DocEnd,
}

impl Editor {
    /// Moves (or extends) every selection by `motion`.
    pub fn move_carets(&mut self, motion: Motion, extend: bool) {
        let rope = &self.rope;
        let sels: Vec<Selection> = self
            .sels
            .iter()
            .map(|s| {
                // Collapsing a selection with Left/Right goes to its edge.
                if !extend && !s.is_empty() {
                    match motion {
                        Motion::Left => return Selection::caret(s.start()),
                        Motion::Right => return Selection::caret(s.end()),
                        _ => {}
                    }
                }
                let h = s.head;
                let target = match motion {
                    Motion::Left => prev_grapheme(rope, h),
                    Motion::Right => next_grapheme(rope, h),
                    Motion::WordLeft => prev_word(rope, h),
                    Motion::WordRight => next_word(rope, h),
                    Motion::Home => smart_home(self, h),
                    Motion::End => line_end(rope, rope.char_to_line(h)),
                    Motion::DocStart => 0,
                    Motion::DocEnd => rope.len_chars(),
                };
                if extend { Selection::new(s.anchor, target) } else { Selection::caret(target) }
            })
            .collect();
        let primary = self.primary;
        self.set_selections_with_primary(sels, primary);
    }

    /// Moves every caret `delta` logical lines, keeping display columns from `goals`
    /// (one per selection; pass the current columns on the first move).
    pub fn move_vertical(&mut self, delta: isize, extend: bool, goals: &[usize]) {
        let last_line = self.rope.len_lines() - 1;
        let tw = self.tab_width;
        let sels: Vec<Selection> = self
            .sels
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let line = self.rope.char_to_line(s.head);
                let goal = goals.get(i).copied().unwrap_or_else(|| display_col(&self.rope, s.head, tw));
                let target_line = line as isize + delta;
                let target = if target_line < 0 {
                    0
                } else if target_line as usize > last_line {
                    self.rope.len_chars()
                } else {
                    pos_at_display_col(&self.rope, target_line as usize, goal, tw)
                };
                if extend { Selection::new(s.anchor, target) } else { Selection::caret(target) }
            })
            .collect();
        let primary = self.primary;
        self.set_selections_with_primary(sels, primary);
    }

    /// Display columns of every selection head (goal columns for vertical movement).
    pub fn goal_columns(&self) -> Vec<usize> {
        self.sels.iter().map(|s| display_col(&self.rope, s.head, self.tab_width)).collect()
    }

    /// Adds a caret on the line above (`dir = -1`) or below (`dir = 1`) the outermost caret.
    pub fn add_caret_vertical(&mut self, dir: isize) {
        let anchor_sel = if dir < 0 { self.sels[0] } else { *self.sels.last().unwrap() };
        let line = self.rope.char_to_line(anchor_sel.head) as isize + dir;
        if line < 0 || line as usize >= self.rope.len_lines() {
            return;
        }
        let col = display_col(&self.rope, anchor_sel.head, self.tab_width);
        let pos = pos_at_display_col(&self.rope, line as usize, col, self.tab_width);
        self.add_selection(Selection::caret(pos));
    }

    pub fn select_all(&mut self) {
        let len = self.rope.len_chars();
        self.set_selections(vec![Selection::new(0, len)]);
    }

    /// Selects the whole line(s) of every selection, including the line ending.
    pub fn select_line(&mut self) {
        let sels: Vec<Selection> = self
            .sels
            .iter()
            .map(|s| {
                let l0 = self.line_of(s.start());
                let l1 = self.line_of(s.end());
                Selection::new(self.line_start(l0), self.line_full_end(l1))
            })
            .collect();
        self.set_selections(sels);
    }
}
