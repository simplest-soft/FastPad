//! Markdown lexer.

use super::Lx;
use crate::syntax::Tok;

const MD_FENCE_BACKTICK: u8 = 1;
const MD_FENCE_TILDE: u8 = 2;
const MD_HTML_COMMENT: u8 = 4;

pub(super) fn lex_markdown(lx: &mut Lx, state: u8) -> u8 {
    let t = std::str::from_utf8(lx.b).unwrap_or("");
    let trimmed = t.trim_start();
    let ind = t.len() - trimmed.len();
    if let Some(st) = continue_block(lx, state, trimmed) {
        return st;
    }
    if let Some(st) = whole_line_block(lx, trimmed, ind) {
        return st;
    }
    lx.i = ind;
    if trimmed.starts_with('>') {
        let e = lx.b[ind..].iter().position(|&c| c != b'>' && c != b' ').map_or(lx.len(), |p| ind + p);
        lx.push(ind, e, Tok::Keyword);
        lx.i = e;
    }
    list_marker(lx);
    if lx.at("<!--") && lx.find_from(lx.i, b"-->").is_none() {
        lx.rest(Tok::Comment);
        return MD_HTML_COMMENT;
    }
    let from = lx.i;
    md_inline(lx, from);
    0
}

/// A fenced code block or HTML comment from the previous line: its state for the next line,
/// or None outside them.
fn continue_block(lx: &mut Lx, state: u8, trimmed: &str) -> Option<u8> {
    match state {
        MD_FENCE_BACKTICK | MD_FENCE_TILDE => {
            let fence = if state == MD_FENCE_BACKTICK { "```" } else { "~~~" };
            lx.rest(Tok::Code);
            Some(if trimmed.starts_with(fence) { 0 } else { state })
        }
        MD_HTML_COMMENT => Some(match lx.find_from(0, b"-->") {
            Some(e) => {
                lx.push(0, e, Tok::Comment);
                lx.i = e;
                md_inline(lx, e);
                0
            }
            None => {
                lx.rest(Tok::Comment);
                state
            }
        }),
        _ => None,
    }
}

/// Lines coloured whole: a code fence, indented code, an ATX heading or a thematic break.
/// Returns the state for the next line, or None for other lines.
fn whole_line_block(lx: &mut Lx, trimmed: &str, ind: usize) -> Option<u8> {
    let (tok, next) = if ind < 4 && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
        let closed_same_line = trimmed.starts_with("```") && trimmed[3..].contains("```");
        (
            Tok::Code,
            if closed_same_line {
                0
            } else if trimmed.starts_with("```") {
                MD_FENCE_BACKTICK
            } else {
                MD_FENCE_TILDE
            },
        )
    } else if ind >= 4 && !trimmed.is_empty() {
        (Tok::Code, 0)
    } else if ind < 4 && is_atx_heading(trimmed) {
        (Tok::Heading, 0)
    } else if is_thematic_break(trimmed.trim_end()) {
        (Tok::Punct, 0)
    } else {
        return None;
    };
    lx.rest(tok);
    Some(next)
}

/// 1 to 6 `#` followed by a space or the end of the line.
fn is_atx_heading(trimmed: &str) -> bool {
    let hashes = trimmed.bytes().take_while(|&c| c == b'#').count();
    hashes > 0 && hashes <= 6 && (trimmed.len() == hashes || trimmed.as_bytes()[hashes] == b' ')
}

/// `---`, `***`, `___` (spaces allowed) or a setext `===` underline.
fn is_thematic_break(tt: &str) -> bool {
    let only = |mark: char| tt.chars().all(|c| c == mark || c == ' ');
    tt.len() >= 3 && (only('-') || only('*') || only('_') || tt.chars().all(|c| c == '=')) && tt.chars().filter(|c| !c.is_whitespace()).count() >= 3
}

/// A bullet (`- `, `* `, `+ `) or ordered (`1. `, `1) `) list marker, and a task box after it.
fn list_marker(lx: &mut Lx) {
    let rest = &lx.b[lx.i..];
    let len = if rest.len() >= 2 && matches!(rest[0], b'-' | b'*' | b'+') && rest[1] == b' ' {
        2
    } else {
        let d = rest.iter().take_while(|c| c.is_ascii_digit()).count();
        if d > 0 && d < 10 && rest.len() > d + 1 && matches!(rest[d], b'.' | b')') && rest[d + 1] == b' ' { d + 2 } else { 0 }
    };
    if len == 0 {
        return;
    }
    let s = lx.i;
    lx.push(s, s + len, Tok::Keyword);
    lx.i += len;
    if lx.at("[ ] ") || lx.at("[x] ") || lx.at("[X] ") {
        let s = lx.i;
        lx.push(s, s + 3, Tok::Keyword);
        lx.i += 3;
    }
}

fn md_inline(lx: &mut Lx, from: usize) {
    let b = lx.b;
    lx.i = from;
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'\\' if s + 1 < b.len() && b[s + 1].is_ascii_punctuation() => {
                lx.push(s, s + 2, Tok::Escape);
                lx.i += 2;
            }
            b'`' => code_span(lx),
            b'*' | b'_' => emphasis(lx, c),
            b'~' if lx.peek(1) == b'~' => match lx.find_from(s + 2, b"~~") {
                Some(e) => {
                    lx.push(s, e, Tok::Comment);
                    lx.i = e;
                }
                None => lx.i += 2,
            },
            b'!' | b'[' => link(lx, c),
            b'<' => angle_bracket(lx),
            b'h' if lx.at("http://") || lx.at("https://") => {
                let e = b[s..].iter().position(|&c| c == b' ' || c == b')' || c == b'>').map(|p| s + p).unwrap_or(b.len());
                lx.push(s, e, Tok::Link);
                lx.i = e;
            }
            _ => lx.i += 1,
        }
    }
}

/// A code span closed by as many backticks as opened it.
fn code_span(lx: &mut Lx) {
    let (b, s) = (lx.b, lx.i);
    let n = b[s..].iter().take_while(|&&c| c == b'`').count();
    match lx.find_from(s + n, &vec![b'`'; n]) {
        Some(e) => {
            lx.push(s, e, Tok::Code);
            lx.i = e;
        }
        None => lx.i += n,
    }
}

/// Up to three `*` or `_` closed by the same run (not before a space; `_` not inside words).
fn emphasis(lx: &mut Lx, c: u8) {
    let (b, s) = (lx.b, lx.i);
    let n = b[s..].iter().take_while(|&&x| x == c).count().min(3);
    let ok_open = s + n < b.len() && b[s + n] != b' ' && (c == b'*' || s == 0 || !b[s - 1].is_ascii_alphanumeric());
    if ok_open
        && let Some(e) = lx.find_from(s + n, &vec![c; n])
        && e - n > s + n
        && b[e - n - 1] != b' '
    {
        lx.push(s, e, Tok::Emphasis);
        lx.i = e;
    } else {
        lx.i += n;
    }
}

/// `[text](url)`, `[text][ref]`, `![image](url)`, or a `[ref]: url` definition.
fn link(lx: &mut Lx, c: u8) {
    let (b, s) = (lx.b, lx.i);
    let open = if c == b'!' { s + 1 } else { s };
    let close = if b.get(open) == Some(&b'[') { b[open..].iter().position(|&c| c == b']').map(|p| open + p) } else { None };
    let Some(close) = close else {
        lx.i += 1;
        return;
    };
    let after = close + 1;
    let up_to = |end: u8| b[after..].iter().position(|&c| c == end).map(|p| after + p + 1).unwrap_or(b.len());
    let e = match b.get(after) {
        Some(b'(') => up_to(b')'),
        Some(b'[') => up_to(b']'),
        Some(b':') => {
            lx.push(s, after + 1, Tok::Link);
            lx.rest(Tok::String);
            return;
        }
        _ => after,
    };
    lx.push(s, e, Tok::Link);
    lx.i = e;
}

/// `<https://...>` or `<a@b>` (a link), or an HTML tag.
fn angle_bracket(lx: &mut Lx) {
    let (b, s) = (lx.b, lx.i);
    match b[s..].iter().position(|&c| c == b'>').map(|p| s + p + 1) {
        Some(e) if b[s + 1..e - 1].iter().all(|&c| c != b' ') && e > s + 2 => {
            let inner = &b[s + 1..e - 1];
            let tok = if inner.windows(3).any(|w| w == b"://") || inner.contains(&b'@') { Tok::Link } else { Tok::Tag };
            lx.push(s, e, tok);
            lx.i = e;
        }
        _ => lx.i += 1,
    }
}
