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
            match lx.find_from(s, b"*/") {
                Some(e) => {
                    lx.push(s, e, Tok::Comment);
                    lx.i = e;
                    in_comment = false;
                }
                None => lx.rest(Tok::Comment),
            }
            continue;
        }
        let c = b[s];
        if lx.at("/*") {
            lx.i += 2;
            lx.push(s, s + 2, Tok::Comment);
            in_comment = true;
            continue;
        }
        if lx.at("//") && (s == 0 || b[s - 1] != b':') {
            lx.rest(Tok::Comment);
            break;
        }
        match c {
            b'{' => {
                depth += 1;
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'}' => {
                depth = (depth - 1).max(0);
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'"' | b'\'' => {
                let (e, _) = lx.string_end(s + 1, c, true, false);
                lx.push(s, e, Tok::String);
                lx.i = e;
            }
            b'@' | b'$' => {
                let mut e = s + 1;
                while e < b.len() && (is_ident(b[e]) || b[e] == b'-') {
                    e += 1;
                }
                lx.push(s, e, if c == b'@' { Tok::Keyword } else { Tok::Variable });
                lx.i = e;
            }
            b'#' if depth > 0 => {
                let e = lx.ident_end(s + 1);
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            b'#' | b'.' if depth == 0 || (depth > 0 && !lx.peek(1).is_ascii_digit()) && is_ident_start(lx.peek(1)) => {
                let mut e = s + 1;
                while e < b.len() && (is_ident(b[e]) || b[e] == b'-') {
                    e += 1;
                }
                lx.push(s, e, Tok::Type);
                lx.i = e;
            }
            b'0'..=b'9' => {
                let mut e = lx.number_end(s);
                while e < b.len() && (b[e] == b'%') {
                    e += 1;
                }
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            b'-' if lx.peek(1).is_ascii_digit() => {
                let e = lx.number_end(s + 1);
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            _ if is_ident_start(c) || c == b'-' => {
                let mut e = s;
                while e < b.len() && (is_ident(b[e]) || b[e] == b'-') {
                    e += 1;
                }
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
                lx.push(s, e, tok);
                lx.i = e;
            }
            b':' | b';' | b',' | b'>' | b'+' | b'~' | b'(' | b')' => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            _ => lx.i += 1,
        }
    }
    (in_comment as u8) | ((depth.min(127) as u8) << 1)
}
