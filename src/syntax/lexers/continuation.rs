//! Multi-line constructs of the generic lexer: comments, strings and raw strings that continue on the next line.

use super::Lx;
use super::spec::*;
use crate::syntax::Tok;

/// Continues a multi-line construct; returns the new state (0 when it ended on this line).
pub(super) fn continue_state(lx: &mut Lx, sp: &Spec, state: u8) -> u8 {
    let start = lx.i;
    let close = |lx: &mut Lx, pat: &[u8], tok: Tok| -> bool {
        match lx.find_from(lx.i, pat) {
            Some(e) => {
                lx.push(start, e, tok);
                lx.i = e;
                true
            }
            None => {
                lx.rest(tok);
                false
            }
        }
    };
    match state {
        ST_BLOCK => {
            let end = sp.block_comment.map(|b| b.1).unwrap_or("*/");
            if close(lx, end.as_bytes(), Tok::Comment) { 0 } else { ST_BLOCK }
        }
        ST_PS_COMMENT => {
            if close(lx, b"#>", Tok::Comment) {
                0
            } else {
                ST_PS_COMMENT
            }
        }
        ST_TRIPLE_DQ => {
            if close(lx, b"\"\"\"", Tok::String) {
                0
            } else {
                ST_TRIPLE_DQ
            }
        }
        ST_TRIPLE_SQ => {
            if close(lx, b"'''", Tok::String) {
                0
            } else {
                ST_TRIPLE_SQ
            }
        }
        ST_BACKTICK => {
            let (e, closed) = lx.string_end(lx.i, b'`', sp.sq_strings, false);
            lx.push(start, e, Tok::String);
            lx.i = e;
            if closed { 0 } else { ST_BACKTICK }
        }
        ST_VERBATIM => {
            let (e, closed) = lx.string_end(lx.i, b'"', false, true);
            lx.push(start, e, Tok::String);
            lx.i = e;
            if closed { 0 } else { ST_VERBATIM }
        }
        ST_DQ => {
            let (e, closed) = lx.string_end(lx.i, b'"', !sp.ps_here, sp.ps_here);
            lx.push(start, e, Tok::String);
            lx.i = e;
            if closed { 0 } else { ST_DQ }
        }
        ST_HERE_DQ | ST_HERE_SQ => {
            let end = if state == ST_HERE_DQ { "\"@" } else { "'@" };
            if lx.b.starts_with(end.as_bytes()) {
                lx.push(0, 2, Tok::String);
                lx.i = 2;
                0
            } else {
                lx.rest(Tok::String);
                state
            }
        }
        s if (ST_RUST_RAW..ST_RUST_RAW + 16).contains(&s) => {
            let hashes = (s - ST_RUST_RAW) as usize;
            let mut pat = vec![b'"'];
            pat.extend(std::iter::repeat_n(b'#', hashes));
            if close(lx, &pat, Tok::String) { 0 } else { s }
        }
        s if (ST_CPP_RAW..ST_CPP_RAW + 16).contains(&s) => {
            let dl = (s - ST_CPP_RAW) as usize;
            let b = lx.b;
            let mut j = lx.i;
            while j < b.len() {
                if b[j] == b')' && j + dl + 1 < b.len() + 1 && b.get(j + dl + 1) == Some(&b'"') {
                    lx.push(start, j + dl + 2, Tok::String);
                    lx.i = j + dl + 2;
                    return 0;
                }
                j += 1;
            }
            lx.rest(Tok::String);
            s
        }
        s if (ST_NESTED + 1..ST_NESTED + 16).contains(&s) => {
            let mut depth = (s - ST_NESTED) as i32;
            let b = lx.b;
            let mut j = lx.i;
            while j < b.len() {
                if b[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if b[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        lx.push(start, j, Tok::Comment);
                        lx.i = j;
                        return 0;
                    }
                } else {
                    j += 1;
                }
            }
            lx.rest(Tok::Comment);
            ST_NESTED + depth.min(15) as u8
        }
        _ => 0,
    }
}

pub(super) fn pending_state(_lx: &Lx) -> Option<u8> {
    let s = PENDING.with(|p| p.replace(0));
    if s != 0 { Some(s) } else { None }
}

/// Handles a prefixed string literal; a multi-line one leaves its state in PENDING.
pub(super) fn continue_prefix(lx: &mut Lx, sp: &Spec, s: usize) {
    let b = lx.b;
    let q = b[lx.i];
    if sp.triple_quotes && b[lx.i..].starts_with(if q == b'"' { b"\"\"\"" } else { b"'''" }) {
        lx.i += 3;
        let st = continue_state(lx, sp, if q == b'"' { ST_TRIPLE_DQ } else { ST_TRIPLE_SQ });
        fix_start(lx, s);
        PENDING.with(|p| p.set(st));
        return;
    }
    if sp.multiline_dq && q == b'"' {
        lx.i += 1;
        let st = continue_state(lx, sp, ST_DQ);
        fix_start(lx, s);
        PENDING.with(|p| p.set(st));
        return;
    }
    let raw = std::str::from_utf8(&b[s..lx.i]).unwrap_or("").to_ascii_lowercase().contains('r');
    let (e, _) = lx.string_end(lx.i + 1, q, !raw, false);
    lx.push(s, e, Tok::String);
    lx.i = e;
}

/// Extends the last pushed span back to `s` (the construct's opening delimiter).
pub(super) fn fix_start(lx: &mut Lx, s: usize) {
    if let Some(l) = lx.out.last_mut()
        && (l.start as usize) >= s
    {
        l.start = s as u32;
        // Merge with a previous span of the same token that now touches it.
        let n = lx.out.len();
        if n >= 2 && lx.out[n - 2].end as usize == s && lx.out[n - 2].tok == lx.out[n - 1].tok {
            let last = lx.out.pop().unwrap();
            lx.out.last_mut().unwrap().end = last.end;
        }
    } else {
        // Nothing was pushed (empty construct): colour the delimiter itself.
        let e = lx.i;
        lx.push(s, e, Tok::String);
    }
}

thread_local! {
    static PENDING: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}
