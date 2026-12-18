//! Re-indenting by structure (YAML, Python) and by braces (C-like languages).

use crate::syntax::{Lang, Span, Tok, lex_line};

/// Re-indents by structure (indent levels from relative indentation), for YAML and Python.
/// Block scalars (YAML `|`/`>`) and continuation lines keep their relative indentation.
pub fn indent_structure(text: &str, unit: &str, yaml: bool) -> String {
    let unit = if yaml && unit.contains('\t') { "  " } else { unit };
    let mut r = Restructure { unit, yaml, out: String::new(), stack: vec![0], block: None, in_triple: None };
    // A final line ending does not start another (empty) line.
    let body = text.strip_suffix('\n').unwrap_or(text);
    for line in body.split('\n') {
        r.line(line.trim_end_matches('\r'));
    }
    let mut out = r.out;
    if out.ends_with('\n') && !text.ends_with('\n') {
        out.pop();
    }
    out
}

/// A YAML block scalar being copied: (parent indent, its new indent, indent of its first
/// content line, once seen).
type BlockScalar = (usize, usize, usize);

struct Restructure<'a> {
    unit: &'a str,
    yaml: bool,
    out: String,
    /// Original indents of the enclosing levels.
    stack: Vec<usize>,
    block: Option<BlockScalar>,
    /// The quotes of a Python triple-quoted string left open.
    in_triple: Option<&'static str>,
}

impl Restructure<'_> {
    fn line(&mut self, line: &str) {
        let expanded = line.replacen('\t', "    ", line.len() - line.trim_start().len());
        let t = expanded.trim_start();
        let ind = expanded.len() - t.len();
        if let Some(q) = self.in_triple {
            self.push_line("", line.trim_end());
            if line.matches(q).count() % 2 == 1 {
                self.in_triple = None;
            }
        } else if t.is_empty() {
            self.out.push('\n');
        } else if !self.block_scalar_line(ind, t) {
            let new_ind = self.unit.repeat(self.level_of(ind));
            self.push_line(&new_ind, t.trim_end());
            self.note_openers(t, ind, new_ind.len());
        }
    }

    fn push_line(&mut self, indent: &str, text: &str) {
        self.out.push_str(indent);
        self.out.push_str(text);
        self.out.push('\n');
    }

    /// Copies a line of a block scalar with its indent relative to the first one. False when
    /// the line is not in one (which ends it).
    fn block_scalar_line(&mut self, ind: usize, t: &str) -> bool {
        let Some((parent, base, first)) = &mut self.block else { return false };
        if ind <= *parent {
            self.block = None;
            return false;
        }
        if *first == usize::MAX {
            *first = ind;
        }
        let pad = " ".repeat(*base + ind.saturating_sub(*first));
        self.push_line(&pad, t.trim_end());
        true
    }

    /// The level of a line with original indent `ind`: deeper than the enclosing one opens a
    /// level, shallower closes levels.
    fn level_of(&mut self, ind: usize) -> usize {
        while self.stack.len() > 1 && *self.stack.last().unwrap() > ind {
            self.stack.pop();
        }
        if *self.stack.last().unwrap() < ind {
            self.stack.push(ind);
        }
        self.stack.len() - 1
    }

    /// Notes a YAML block scalar header or an unclosed Python triple-quoted string.
    fn note_openers(&mut self, t: &str, ind: usize, new_ind: usize) {
        if self.yaml {
            let code = t.split(" #").next().unwrap_or(t).trim_end();
            if ["|", ">", "|-", ">-", "|+", ">+"].iter().any(|h| code.ends_with(h)) {
                self.block = Some((ind, new_ind + self.unit.len(), usize::MAX));
            }
        } else {
            for q in ["\"\"\"", "'''"] {
                if t.matches(q).count() % 2 == 1 {
                    self.in_triple = Some(q);
                }
            }
        }
    }
}

/// Reindents a brace language: depth from `{[(` outside strings and comments. Lines inside
/// multi-line comments or strings are left unchanged; preprocessor lines stay at column 0.
pub fn reindent_braces(lang: Lang, text: &str, unit: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut depth: i32 = 0;
    let mut state = 0u8;
    let mut spans: Vec<Span> = Vec::new();
    let lines: Vec<&str> = text.split('\n').collect();
    for (n, raw) in lines.iter().enumerate() {
        let line = raw.trim_end_matches('\r');
        let start_state = state;
        spans.clear();
        state = lex_line(lang, line, state, &mut spans);
        let t = line.trim();
        let (opens, leading_closes) = bracket_counts(line, &spans);
        // The CSS lexer keeps its brace depth in the state; only bit 0 means "in a comment".
        let inside = if lang == Lang::Css { start_state & 1 != 0 } else { start_state != 0 };
        if inside || t.is_empty() {
            // Inside a multi-line comment/string, or blank: keep (trimmed of trailing spaces).
            out.push_str(if t.is_empty() { "" } else { line.trim_end() });
        } else if t.starts_with('#') && matches!(lang, Lang::C | Lang::Cpp | Lang::CSharp) {
            out.push_str(t);
        } else {
            out.push_str(&unit.repeat((depth - leading_closes).max(0) as usize));
            out.push_str(t);
        }
        depth = (depth + opens).max(0);
        if n + 1 < lines.len() {
            out.push('\n');
        }
    }
    out
}

/// Brackets in the code of a line (not in strings or comments): opened minus closed, and
/// the closing ones before any other code.
fn bracket_counts(line: &str, spans: &[Span]) -> (i32, i32) {
    let code_at = |pos: usize| !spans.iter().any(|s| (s.start as usize) <= pos && pos < s.end as usize && matches!(s.tok, Tok::String | Tok::Comment));
    let mut opens = 0i32;
    let mut leading_closes = 0i32;
    let mut seen_code = false;
    for (i, c) in line.char_indices() {
        if !code_at(i) {
            seen_code |= !c.is_whitespace();
            continue;
        }
        match c {
            '{' | '[' | '(' => opens += 1,
            '}' | ']' | ')' => {
                if !seen_code {
                    leading_closes += 1;
                }
                opens -= 1;
            }
            c if !c.is_whitespace() => seen_code = true,
            _ => {}
        }
    }
    (opens, leading_closes)
}
