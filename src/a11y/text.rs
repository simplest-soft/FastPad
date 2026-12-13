//! Text units for UI Automation's text pattern: boundaries of characters, words, lines and
//! the whole document in a rope, in character offsets.
//!
//! Following UI Automation's conventions, a word includes the spaces after it and a line
//! includes its line break.

use ropey::Rope;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Char,
    Word,
    Line,
    Document,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Space,
    Break,
    Word,
    Punct,
}

fn class(c: char) -> Class {
    match c {
        '\n' | '\r' => Class::Break,
        c if c.is_whitespace() => Class::Space,
        c if c.is_alphanumeric() || c == '_' => Class::Word,
        _ => Class::Punct,
    }
}

/// Whether a word starts at `pos`: a word or punctuation character that does not continue a
/// run of the same kind, or the first character after a line break.
fn word_start(rope: &Rope, pos: usize) -> bool {
    if pos >= rope.len_chars() {
        return false;
    }
    let c = class(rope.char(pos));
    if pos == 0 {
        return true;
    }
    let p = class(rope.char(pos - 1));
    match c {
        Class::Space => p == Class::Break,
        Class::Break => p != Class::Break || rope.char(pos - 1) == '\n',
        _ => c != p,
    }
}

/// Whether `pos` is a boundary of `unit` (unit starts, and the document end).
pub fn is_boundary(rope: &Rope, pos: usize, unit: Unit) -> bool {
    let len = rope.len_chars();
    if pos == 0 || pos == len {
        return true;
    }
    if pos > len {
        return false;
    }
    match unit {
        Unit::Char => true,
        Unit::Word => word_start(rope, pos),
        Unit::Line => rope.line_to_char(rope.char_to_line(pos)) == pos,
        Unit::Document => false,
    }
}

/// The first boundary after `pos`, if any.
pub fn next_boundary(rope: &Rope, pos: usize, unit: Unit) -> Option<usize> {
    let len = rope.len_chars();
    if pos >= len {
        return None;
    }
    Some(match unit {
        Unit::Char => pos + 1,
        Unit::Document => len,
        Unit::Line => {
            let l = rope.char_to_line(pos);
            if l + 1 < rope.len_lines() { rope.line_to_char(l + 1) } else { len }
        }
        Unit::Word => (pos + 1..=len).find(|&p| is_boundary(rope, p, Unit::Word)).unwrap_or(len),
    })
}

/// The last boundary before `pos`, if any.
pub fn prev_boundary(rope: &Rope, pos: usize, unit: Unit) -> Option<usize> {
    let pos = pos.min(rope.len_chars());
    if pos == 0 {
        return None;
    }
    Some(match unit {
        Unit::Char => pos - 1,
        Unit::Document => 0,
        Unit::Line => {
            let l = rope.char_to_line(pos - 1);
            rope.line_to_char(l)
        }
        Unit::Word => (0..pos).rev().find(|&p| is_boundary(rope, p, Unit::Word)).unwrap_or(0),
    })
}

/// The unit containing `pos`: from the boundary at or before it to the next one.
pub fn enclosing(rope: &Rope, pos: usize, unit: Unit) -> (usize, usize) {
    let len = rope.len_chars();
    let pos = pos.min(len);
    let start = if is_boundary(rope, pos, unit) && pos < len { pos } else { prev_boundary(rope, pos, unit).unwrap_or(0) };
    let start = if unit == Unit::Document { 0 } else { start };
    let end = next_boundary(rope, start, unit).unwrap_or(len);
    (start, end)
}

/// Moves `pos` by `count` boundaries (negative: backwards). Returns the new position and how
/// many boundaries were crossed.
pub fn move_by(rope: &Rope, pos: usize, unit: Unit, count: i32) -> (usize, i32) {
    let mut p = pos.min(rope.len_chars());
    let mut moved = 0;
    while moved < count.unsigned_abs() as i32 {
        let next = if count > 0 { next_boundary(rope, p, unit) } else { prev_boundary(rope, p, unit) };
        match next {
            Some(n) => p = n,
            None => break,
        }
        moved += 1;
    }
    (p, if count < 0 { -moved } else { moved })
}

/// Case-insensitive or exact search of `needle` in `rope[start..end]`, from either end.
/// Returns the character range of the match.
pub fn find(rope: &Rope, start: usize, end: usize, needle: &str, backward: bool, ignore_case: bool) -> Option<(usize, usize)> {
    let fold = |c: char| if ignore_case { c.to_lowercase().next().unwrap_or(c) } else { c };
    let hay: Vec<char> = rope.slice(start.min(end)..end.min(rope.len_chars())).chars().map(fold).collect();
    let pat: Vec<char> = needle.chars().map(fold).collect();
    if pat.is_empty() || pat.len() > hay.len() {
        return None;
    }
    let at = |i: usize| hay[i..i + pat.len()] == pat[..];
    let last = hay.len() - pat.len();
    let i = if backward { (0..=last).rev().find(|&i| at(i)) } else { (0..=last).find(|&i| at(i)) }?;
    Some((start + i, start + i + pat.len()))
}
