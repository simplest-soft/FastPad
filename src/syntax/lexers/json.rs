//! JSON lexer.

use super::Lx;
use crate::syntax::Tok;

pub(super) fn lex_json(lx: &mut Lx) -> u8 {
    let b = lx.b;
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        if lx.at("//") {
            lx.rest(Tok::Comment);
            break;
        }
        if lx.at("/*") {
            let e = lx.find_from(s + 2, b"*/").unwrap_or(b.len());
            lx.push(s, e, Tok::Comment);
            lx.i = e;
            continue;
        }
        match c {
            b'"' => {
                let (e, _) = lx.string_end(s + 1, b'"', true, false);
                let mut j = e;
                while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
                    j += 1;
                }
                let tok = if j < b.len() && b[j] == b':' { Tok::Attribute } else { Tok::String };
                lx.push(s, e, tok);
                lx.i = e;
            }
            b'-' | b'0'..=b'9' => {
                let e = lx.number_end(s + 1);
                lx.push(s, e, Tok::Number);
                lx.i = e;
            }
            b't' | b'f' | b'n' => {
                let e = lx.ident_end(s);
                let w = &b[s..e];
                if w == b"true" || w == b"false" || w == b"null" {
                    lx.push(s, e, Tok::Constant);
                }
                lx.i = e.max(s + 1);
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' => {
                lx.push(s, s + 1, Tok::Punct);
                lx.i += 1;
            }
            _ => lx.i += 1,
        }
    }
    0
}
