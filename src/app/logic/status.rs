//! Status-bar items.

use super::text::group_thousands;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKind {
    Message,
    Position,
    Selection,
    Chars,
    Indent,
    Encoding,
    LineEnding,
    Language,
    Wrap,
    Modified,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatusItem {
    pub kind: StatusKind,
    pub text: String,
}

/// Inputs for the status bar.
pub struct StatusInfo<'a> {
    pub line: usize,
    pub col: usize,
    pub sel_chars: usize,
    pub sel_lines: usize,
    pub carets: usize,
    pub total_chars: usize,
    /// (spaces, size)
    pub indent: (bool, usize),
    pub encoding: &'a str,
    pub line_ending: &'a str,
    pub language: &'a str,
    pub wrap: bool,
    pub modified: bool,
    pub message: &'a str,
}

/// Status bar items, left to right (the message first).
pub fn status_items(s: &StatusInfo) -> Vec<StatusItem> {
    let mut v = Vec::new();
    v.push(StatusItem { kind: StatusKind::Message, text: s.message.to_string() });
    v.push(StatusItem { kind: StatusKind::Position, text: format!("Ln {}, Col {}", s.line + 1, s.col + 1) });
    let sel = if s.carets > 1 {
        format!("{} carets", s.carets)
    } else if s.sel_chars > 0 {
        if s.sel_lines > 1 { format!("Sel {} ({} lines)", s.sel_chars, s.sel_lines) } else { format!("Sel {}", s.sel_chars) }
    } else {
        String::new()
    };
    v.push(StatusItem { kind: StatusKind::Selection, text: sel });
    v.push(StatusItem { kind: StatusKind::Chars, text: format!("{} chars", group_thousands(s.total_chars)) });
    let (spaces, size) = s.indent;
    v.push(StatusItem { kind: StatusKind::Indent, text: if spaces { format!("Spaces: {size}") } else { format!("Tab Size: {size}") } });
    v.push(StatusItem { kind: StatusKind::Encoding, text: s.encoding.to_string() });
    v.push(StatusItem { kind: StatusKind::LineEnding, text: s.line_ending.to_string() });
    v.push(StatusItem { kind: StatusKind::Language, text: s.language.to_string() });
    v.push(StatusItem { kind: StatusKind::Wrap, text: if s.wrap { "Wrap".into() } else { "No Wrap".into() } });
    v.push(StatusItem { kind: StatusKind::Modified, text: if s.modified { "Modified".into() } else { "Saved".into() } });
    v
}
