//! Windows batch file lexer.

use super::spec::in_list;
use super::{Lx, is_ident, is_ident_start};
use crate::syntax::Tok;

pub(super) fn lex_batch(lx: &mut Lx) -> u8 {
    const KW: &[&str] = &[
        "echo",
        "set",
        "if",
        "else",
        "goto",
        "call",
        "for",
        "in",
        "do",
        "exit",
        "not",
        "exist",
        "defined",
        "errorlevel",
        "setlocal",
        "endlocal",
        "shift",
        "pushd",
        "popd",
        "cd",
        "chdir",
        "copy",
        "del",
        "move",
        "md",
        "mkdir",
        "rd",
        "rmdir",
        "start",
        "title",
        "pause",
        "cls",
        "type",
        "equ",
        "neq",
        "lss",
        "leq",
        "gtr",
        "geq",
        "nul",
        "off",
        "on",
        "enabledelayedexpansion",
        "enableextensions",
    ];
    let b = lx.b;
    let f = b.iter().position(|&c| c != b' ' && c != b'\t' && c != b'@').unwrap_or(b.len());
    let rest_lower: Vec<u8> = b[f..].iter().take(4).map(|c| c.to_ascii_lowercase()).collect();
    if rest_lower.starts_with(b"rem") && (b.len() == f + 3 || matches!(b.get(f + 3), Some(b' ' | b'\t'))) || b[f..].starts_with(b"::") {
        lx.i = f;
        lx.rest(Tok::Comment);
        return 0;
    }
    if b.get(f) == Some(&b':') {
        lx.i = f;
        lx.rest(Tok::Function);
        return 0;
    }
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'%' => {
                let e = if lx.peek(1) == b'%' {
                    s + 3.min(b.len() - s)
                } else if lx.peek(1).is_ascii_digit() || lx.peek(1) == b'~' {
                    let mut e = s + 1;
                    while e < b.len() && (b[e] == b'~' || b[e].is_ascii_alphabetic()) && e < s + 8 {
                        e += 1;
                    }
                    (e + 1).min(b.len())
                } else {
                    b[s + 1..].iter().position(|&c| c == b'%').map(|p| s + p + 2).unwrap_or(s + 1)
                };
                lx.push(s, e, Tok::Variable);
                lx.i = e;
            }
            b'!' => {
                let e = b[s + 1..].iter().position(|&c| c == b'!').map(|p| s + p + 2).filter(|e| *e > s + 2).unwrap_or(s + 1);
                if e > s + 1 {
                    lx.push(s, e, Tok::Variable);
                }
                lx.i = e;
            }
            b'"' => {
                let (e, _) = lx.string_end(s + 1, b'"', false, false);
                lx.push(s, e, Tok::String);
                lx.i = e;
            }
            b'@' | b'|' | b'&' | b'>' | b'<' | b'(' | b')' | b'=' => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'0'..=b'9' if s == 0 || !is_ident(b[s - 1]) => {
                let e = lx.number_end(s);
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            _ if is_ident_start(c) => {
                let e = lx.ident_end(s);
                let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
                if in_list(KW, w, true) {
                    lx.push(s, e, Tok::Keyword);
                }
                lx.i = e;
            }
            b'/' if is_ident_start(lx.peek(1)) => {
                let e = lx.ident_end(s + 1);
                lx.push(s, e, Tok::Attribute);
                lx.i = e;
            }
            _ => lx.i += 1,
        }
    }
    0
}
