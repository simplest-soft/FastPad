//! CSS, SCSS and Less lexer.

use super::{Lx, is_ident, is_ident_start};
use crate::syntax::Tok;

pub(super) fn lex_css(lx: &mut Lx, state: u8) -> u8 {
    // state: bit0 = in block comment, bits 1..7 = brace depth.
    let mut in_comment = state & 1 != 0;
    let mut depth = (state >> 1) as i32;
    let b = lx.b;
    while lx.i < b.len() {
        let s = lx.i;
        if in_comment {
            in_comment = !close_comment(lx);
        } else if lx.at("/*") {
            lx.i += 2;
            lx.push(s, s + 2, Tok::Comment);
            in_comment = true;
        } else if lx.at("//") && (s == 0 || b[s - 1] != b':') {
            lx.rest(Tok::Comment);
            break;
        } else {
            css_token(lx, &mut depth);
        }
    }
    (in_comment as u8) | ((depth.min(127) as u8) << 1)
}

/// The rest of a block comment; true when it closed on this line.
fn close_comment(lx: &mut Lx) -> bool {
    let s = lx.i;
    match lx.find_from(s, b"*/") {
        Some(e) => {
            lx.push(s, e, Tok::Comment);
            lx.i = e;
            true
        }
        None => {
            lx.rest(Tok::Comment);
            false
        }
    }
}

/// One token outside comments; braces change the nesting `depth` (0: selectors).
fn css_token(lx: &mut Lx, depth: &mut i32) {
    let (b, s) = (lx.b, lx.i);
    let c = b[s];
    let (e, tok) = match c {
        b'{' | b'}' => {
            *depth = if c == b'{' { *depth + 1 } else { (*depth - 1).max(0) };
            (s + 1, Tok::Punct)
        }
        b'"' | b'\'' => (lx.string_end(s + 1, c, true, false).0, Tok::String),
        b'@' => (name_end(b, s + 1), Tok::Keyword),
        b'$' => (name_end(b, s + 1), Tok::Variable),
        // A colour inside a block.
        b'#' if *depth > 0 => (lx.ident_end(s + 1), Tok::Number),
        // An id or class selector.
        b'#' | b'.' if *depth == 0 || (*depth > 0 && !lx.peek(1).is_ascii_digit()) && is_ident_start(lx.peek(1)) => (name_end(b, s + 1), Tok::Type),
        b'0'..=b'9' => {
            let mut e = lx.number_end(s);
            while e < b.len() && b[e] == b'%' {
                e += 1;
            }
            (e, Tok::Number)
        }
        b'-' if lx.peek(1).is_ascii_digit() => (lx.number_end(s + 1), Tok::Number),
        _ if is_ident_start(c) || c == b'-' => word_token(b, s, *depth),
        b':' | b';' | b',' | b'>' | b'+' | b'~' | b'(' | b')' => (s + 1, Tok::Punct),
        _ => {
            lx.i += 1;
            return;
        }
    };
    lx.push(s, e, tok);
    lx.i = e;
}

/// A word: a property name (before `:` in a block), a tag selector (outside blocks), a
/// function call, or a plain value.
fn word_token(b: &[u8], s: usize, depth: i32) -> (usize, Tok) {
    let e = name_end(b, s);
    let mut j = e;
    while j < b.len() && b[j] == b' ' {
        j += 1;
    }
    let tok = if depth > 0 && j < b.len() && b[j] == b':' && !b[e..].contains(&b'{') {
        Tok::Attribute
    } else if depth == 0 {
        Tok::Tag
    } else if j < b.len() && b[j] == b'(' {
        Tok::Function
    } else {
        Tok::Normal
    };
    (e, tok)
}

/// The end of a name (identifier characters and `-`).
fn name_end(b: &[u8], from: usize) -> usize {
    let mut e = from;
    while e < b.len() && (is_ident(b[e]) || b[e] == b'-') {
        e += 1;
    }
    e
}
