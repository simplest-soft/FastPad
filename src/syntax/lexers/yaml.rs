//! YAML lexer.

use super::Lx;
use crate::syntax::Tok;

pub(super) fn lex_yaml(lx: &mut Lx, state: u8) -> u8 {
    let b = lx.b;
    let indent = b.iter().take_while(|&&c| c == b' ').count();
    // Block scalar continuation: state = 0x80 | parent indent.
    if state & 0x80 != 0 {
        let parent = (state & 0x7F) as usize;
        if indent > parent || b.iter().all(|&c| c == b' ') {
            lx.rest(Tok::String);
            return state;
        }
    }
    let mut next = 0u8;
    lx.i = indent;
    if lx.at("---") || lx.at("...") {
        lx.push(indent, indent + 3, Tok::Keyword);
        lx.i += 3;
    }
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'#' if s == 0 || b[s - 1] == b' ' => {
                lx.rest(Tok::Comment);
            }
            b'-' if b.get(s + 1).is_none_or(|&n| n == b' ') => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b'"' | b'\'' => {
                let (e, _) = lx.string_end(s + 1, c, c == b'"', c == b'\'');
                let is_key = b[e..].starts_with(b":");
                lx.push(s, e, if is_key { Tok::Attribute } else { Tok::String });
                lx.i = e;
            }
            b'&' | b'*' if lx.peek(1) != b' ' && lx.peek(1) != 0 => {
                let mut e = s + 1;
                while e < b.len() && !matches!(b[e], b' ' | b',' | b']' | b'}') {
                    e += 1;
                }
                lx.push(s, e, Tok::Variable);
                lx.i = e;
            }
            b'!' => {
                let e = b[s..].iter().position(|&c| c == b' ').map(|p| s + p).unwrap_or(b.len());
                lx.push(s, e, Tok::Type);
                lx.i = e;
            }
            b'|' | b'>' if b[s + 1..].iter().all(|&c| matches!(c, b'-' | b'+' | b'0'..=b'9' | b' ')) || b[s + 1..].windows(2).any(|w| w == b" #") => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
                next = 0x80 | (indent.min(127) as u8);
            }
            b'[' | b']' | b'{' | b'}' | b',' => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            b' ' | b'\t' => lx.i += 1,
            _ => {
                // A plain scalar up to " #", ": " (key) or a flow indicator.
                let mut e = s;
                while e < b.len() {
                    if b[e] == b':' && (e + 1 == b.len() || b[e + 1] == b' ') {
                        break;
                    }
                    if b[e] == b' ' && b.get(e + 1) == Some(&b'#') {
                        break;
                    }
                    if matches!(b[e], b',' | b']' | b'}') && b[..s].iter().any(|&c| c == b'[' || c == b'{') {
                        break;
                    }
                    e += 1;
                }
                let word = std::str::from_utf8(&b[s..e]).unwrap_or("").trim_end();
                let we = s + word.len();
                if e < b.len() && b[e] == b':' {
                    lx.push(s, we, Tok::Attribute);
                    lx.push(e, e + 1, Tok::Punct);
                    lx.i = e + 1;
                } else {
                    let tok = match word {
                        "true" | "false" | "True" | "False" | "TRUE" | "FALSE" | "null" | "Null" | "NULL" | "~" | "yes" | "no" => Tok::Constant,
                        w if w.parse::<f64>().is_ok() || w.starts_with("0x") || w == ".inf" || w == ".nan" => Tok::Number,
                        _ => Tok::Normal,
                    };
                    lx.push(s, we, tok);
                    lx.i = e.max(s + 1);
                }
            }
        }
    }
    next
}
