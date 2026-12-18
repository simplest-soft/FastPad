//! Windows batch file lexer.

use super::spec::in_list;
use super::{Lx, is_ident, is_ident_start};
use crate::syntax::Tok;

/// Commands and operators, matched case-insensitively.
const KEYWORDS: &[&str] = &[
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

pub(super) fn lex_batch(lx: &mut Lx) -> u8 {
    if whole_line_token(lx) {
        return 0;
    }
    let b = lx.b;
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'%' => {
                let e = percent_variable_end(lx, s);
                lx.push(s, e, Tok::Variable);
                lx.i = e;
            }
            b'!' => {
                // !delayed! expansion; a lone `!` is not coloured.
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
                if in_list(KEYWORDS, std::str::from_utf8(&b[s..e]).unwrap_or(""), true) {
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

/// A `rem` or `::` comment, or a `:label`, colours the whole line (after blanks and `@`).
fn whole_line_token(lx: &mut Lx) -> bool {
    let b = lx.b;
    let f = b.iter().position(|&c| c != b' ' && c != b'\t' && c != b'@').unwrap_or(b.len());
    let rest_lower: Vec<u8> = b[f..].iter().take(4).map(|c| c.to_ascii_lowercase()).collect();
    let rem = rest_lower.starts_with(b"rem") && (b.len() == f + 3 || matches!(b.get(f + 3), Some(b' ' | b'\t')));
    let tok = if rem || b[f..].starts_with(b"::") {
        Tok::Comment
    } else if b.get(f) == Some(&b':') {
        Tok::Function
    } else {
        return false;
    };
    lx.i = f;
    lx.rest(tok);
    true
}

/// The end of a `%` variable: `%%x` (for loops), `%1` / `%~dp0` (arguments) or `%name%`.
fn percent_variable_end(lx: &Lx, s: usize) -> usize {
    let b = lx.b;
    if lx.peek(1) == b'%' {
        s + 3.min(b.len() - s)
    } else if lx.peek(1).is_ascii_digit() || lx.peek(1) == b'~' {
        let mut e = s + 1;
        while e < b.len() && (b[e] == b'~' || b[e].is_ascii_alphabetic()) && e < s + 8 {
            e += 1;
        }
        (e + 1).min(b.len())
    } else {
        b[s + 1..].iter().position(|&c| c == b'%').map(|p| s + p + 2).unwrap_or(s + 1)
    }
}
