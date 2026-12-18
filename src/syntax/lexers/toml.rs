//! TOML lexer.

use super::Lx;
use super::spec::{ST_TRIPLE_DQ, ST_TRIPLE_SQ};
use crate::syntax::Tok;

pub(super) fn lex_toml(lx: &mut Lx, state: u8) -> u8 {
    let b = lx.b;
    if state == ST_TRIPLE_DQ || state == ST_TRIPLE_SQ {
        let pat: &[u8] = if state == ST_TRIPLE_DQ { b"\"\"\"" } else { b"'''" };
        match lx.find_from(0, pat) {
            Some(e) => {
                lx.push(0, e, Tok::String);
                lx.i = e;
            }
            None => {
                lx.rest(Tok::String);
                return state;
            }
        }
    }
    let first = b.iter().position(|&c| c != b' ' && c != b'\t');
    if state == 0
        && let Some(f) = first
        && b[f] == b'['
    {
        let e = b.iter().rposition(|&c| c == b']').map(|p| p + 1).unwrap_or(b.len());
        lx.push(f, e, Tok::Tag);
        lx.i = e;
    }
    let mut seen_eq = b[..lx.i].contains(&b'=') || lx.i > 0;
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'#' => {
                lx.rest(Tok::Comment);
            }
            b'"' | b'\'' => {
                let triple: &[u8] = if c == b'"' { b"\"\"\"" } else { b"'''" };
                if b[s..].starts_with(triple) {
                    match lx.find_from(s + 3, triple) {
                        Some(e) => {
                            lx.push(s, e, Tok::String);
                            lx.i = e;
                        }
                        None => {
                            lx.rest(Tok::String);
                            return if c == b'"' { ST_TRIPLE_DQ } else { ST_TRIPLE_SQ };
                        }
                    }
                } else {
                    let (e, _) = lx.string_end(s + 1, c, c == b'"', false);
                    lx.push(s, e, if seen_eq { Tok::String } else { Tok::Attribute });
                    lx.i = e;
                }
            }
            b'=' => {
                seen_eq = true;
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'[' | b']' | b'{' | b'}' | b',' | b'.' => {
                if c == b'{' {
                    seen_eq = false;
                }
                if c == b',' && b[..s].contains(&b'{') {
                    seen_eq = false;
                }
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b' ' | b'\t' => lx.i += 1,
            _ => {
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
        }
    }
    0
}
