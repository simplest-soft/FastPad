//! CSV and TSV lexer (one colour per column).

use super::Lx;
use crate::syntax::Tok;

const CSV_COLORS: [Tok; 6] = [Tok::Normal, Tok::Keyword, Tok::String, Tok::Number, Tok::Type, Tok::Function];

pub(super) fn lex_csv(lx: &mut Lx, state: u8, delim: u8) -> u8 {
    // state: bit7 = inside a quoted field; low bits = column index.
    let mut in_q = state & 0x80 != 0;
    let mut col = (state & 0x7F) as usize;
    let b = lx.b;
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if in_q {
            if c == b'"' {
                if b.get(i + 1) == Some(&b'"') {
                    i += 2;
                    continue;
                }
                in_q = false;
            }
            i += 1;
            continue;
        }
        if c == b'"' {
            in_q = true;
        } else if c == delim {
            lx.push(start, i, CSV_COLORS[col % CSV_COLORS.len()]);
            lx.push(i, i + 1, Tok::Punct);
            col += 1;
            start = i + 1;
        }
        i += 1;
    }
    lx.push(start, b.len(), CSV_COLORS[col % CSV_COLORS.len()]);
    if in_q { 0x80 | (col.min(127) as u8) } else { 0 }
}
