//! TOML lexer.

use super::Lx;
use super::spec::{ST_TRIPLE_DQ, ST_TRIPLE_SQ};
use crate::syntax::Tok;

pub(super) fn lex_toml(lx: &mut Lx, state: u8) -> u8 {
    if (state == ST_TRIPLE_DQ || state == ST_TRIPLE_SQ) && !close_multiline(lx, state, 0) {
        return state;
    }
    if state == 0 {
        table_header(lx);
    }
    let b = lx.b;
    // Values come after `=`: before it, words and strings are keys.
    let mut seen_eq = b[..lx.i].contains(&b'=') || lx.i > 0;
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'#' => lx.rest(Tok::Comment),
            b'"' | b'\'' => {
                if let Some(open) = string(lx, seen_eq) {
                    return open;
                }
            }
            b'=' => {
                seen_eq = true;
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'[' | b']' | b'{' | b'}' | b',' | b'.' => {
                // A new key in an inline table.
                if c == b'{' || (c == b',' && b[..s].contains(&b'{')) {
                    seen_eq = false;
                }
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b' ' | b'\t' => lx.i += 1,
            _ => bare_word(lx, seen_eq),
        }
    }
    0
}

/// Colours a multi-line string from `from` through its closing quotes, or to the end of the
/// line. True when it closed.
fn close_multiline(lx: &mut Lx, state: u8, from: usize) -> bool {
    let quotes: &[u8] = if state == ST_TRIPLE_DQ { b"\"\"\"" } else { b"'''" };
    let start = lx.i;
    match lx.find_from(from, quotes) {
        Some(e) => {
            lx.push(start, e, Tok::String);
            lx.i = e;
            true
        }
        None => {
            lx.rest(Tok::String);
            false
        }
    }
}

/// `[table]` or `[[array]]` first on the line.
fn table_header(lx: &mut Lx) {
    let b = lx.b;
    if let Some(f) = b.iter().position(|&c| c != b' ' && c != b'\t')
        && b[f] == b'['
    {
        let e = b.iter().rposition(|&c| c == b']').map(|p| p + 1).unwrap_or(b.len());
        lx.push(f, e, Tok::Tag);
        lx.i = e;
    }
}

/// A quoted key or string value; a multi-line string left open returns its state.
fn string(lx: &mut Lx, seen_eq: bool) -> Option<u8> {
    let (b, s) = (lx.b, lx.i);
    let c = b[s];
    let triple: &[u8] = if c == b'"' { b"\"\"\"" } else { b"'''" };
    if b[s..].starts_with(triple) {
        let state = if c == b'"' { ST_TRIPLE_DQ } else { ST_TRIPLE_SQ };
        return (!close_multiline(lx, state, s + 3)).then_some(state);
    }
    let (e, _) = lx.string_end(s + 1, c, c == b'"', false);
    lx.push(s, e, if seen_eq { Tok::String } else { Tok::Attribute });
    lx.i = e;
    None
}

/// A bare key (before `=`, up to a dot) or a value: boolean, number or other.
fn bare_word(lx: &mut Lx, seen_eq: bool) {
    let (b, s) = (lx.b, lx.i);
    let mut e = s;
    while e < b.len() && !matches!(b[e], b' ' | b'\t' | b'=' | b',' | b']' | b'}' | b'#' | b'[' | b'{') && !(b[e] == b'.' && !seen_eq) {
        e += 1;
    }
    let e = e.max(s + 1);
    let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
    let tok = if !seen_eq {
        Tok::Attribute
    } else if w == "true" || w == "false" {
        Tok::Constant
    } else if w.starts_with(|c: char| c.is_ascii_digit() || c == '+' || c == '-') || w == "inf" || w == "nan" {
        Tok::Number
    } else {
        Tok::Normal
    };
    lx.push(s, e, tok);
    lx.i = e;
}
