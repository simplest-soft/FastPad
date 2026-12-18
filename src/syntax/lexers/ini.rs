//! INI lexer.

use super::Lx;
use crate::syntax::Tok;

pub(super) fn lex_ini(lx: &mut Lx) -> u8 {
    let b = lx.b;
    let f = b.iter().position(|&c| c != b' ' && c != b'\t').unwrap_or(b.len());
    if f >= b.len() {
        return 0;
    }
    lx.i = f;
    match b[f] {
        b';' | b'#' => lx.rest(Tok::Comment),
        b'[' => lx.rest(Tok::Tag),
        _ => {
            let eq = b.iter().position(|&c| c == b'=' || c == b':');
            if let Some(p) = eq {
                lx.push(f, p, Tok::Attribute);
                lx.push(p, p + 1, Tok::Punct);
                let v = p + 1 + b[p + 1..].iter().take_while(|&&c| c == b' ').count();
                let val = std::str::from_utf8(&b[v..]).unwrap_or("").trim_end();
                let tok = if val.starts_with('"') {
                    Tok::String
                } else if val.parse::<f64>().is_ok() {
                    Tok::Number
                } else if matches!(val.to_ascii_lowercase().as_str(), "true" | "false" | "yes" | "no" | "on" | "off") {
                    Tok::Constant
                } else {
                    Tok::String
                };
                lx.push(v, v + val.len(), tok);
            }
        }
    }
    0
}
