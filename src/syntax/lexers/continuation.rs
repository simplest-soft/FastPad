//! Multi-line constructs of the generic lexer: comments, strings and raw strings that continue on the next line.

use super::Lx;
use super::spec::*;
use crate::syntax::Tok;

/// Continues a multi-line construct; returns the new state (0 when it ended on this line).
pub(super) fn continue_state(lx: &mut Lx, sp: &Spec, state: u8) -> u8 {
    let start = lx.i;
    match state {
        ST_BLOCK => close_at(lx, start, sp.block_comment.map(|b| b.1).unwrap_or("*/").as_bytes(), Tok::Comment, state),
        ST_PS_COMMENT => close_at(lx, start, b"#>", Tok::Comment, state),
        ST_TRIPLE_DQ => close_at(lx, start, b"\"\"\"", Tok::String, state),
        ST_TRIPLE_SQ => close_at(lx, start, b"'''", Tok::String, state),
        ST_BACKTICK => close_quote(lx, start, (b'`', sp.sq_strings, false), state),
        ST_VERBATIM => close_quote(lx, start, (b'"', false, true), state),
        ST_DQ => close_quote(lx, start, (b'"', !sp.ps_here, sp.ps_here), state),
        ST_HERE_DQ | ST_HERE_SQ => continue_here_string(lx, state),
        s if (ST_RUST_RAW..ST_RUST_RAW + 16).contains(&s) => {
            let mut end = vec![b'"'];
            end.extend(std::iter::repeat_n(b'#', (s - ST_RUST_RAW) as usize));
            close_at(lx, start, &end, Tok::String, s)
        }
        s if (ST_CPP_RAW..ST_CPP_RAW + 16).contains(&s) => continue_cpp_raw(lx, start, s),
        s if (ST_NESTED + 1..ST_NESTED + 16).contains(&s) => continue_nested_comment(lx, start, s),
        _ => 0,
    }
}

/// Opens a multi-line construct at `s` whose body starts at `body`; returns its state at the
/// end of the line (0 when it closed on it).
pub(super) fn open_state(lx: &mut Lx, sp: &Spec, s: usize, body: usize, state: u8) -> u8 {
    lx.i = body;
    let st = continue_state(lx, sp, state);
    fix_start(lx, s);
    st
}

/// Colours from `start` through the closing `end`, or to the end of the line (the construct
/// stays open in `state`).
fn close_at(lx: &mut Lx, start: usize, end: &[u8], tok: Tok, state: u8) -> u8 {
    match lx.find_from(lx.i, end) {
        Some(e) => {
            lx.push(start, e, tok);
            lx.i = e;
            0
        }
        None => {
            lx.rest(tok);
            state
        }
    }
}

/// Continues a quoted string: (quote, backslash escapes, doubled quotes).
fn close_quote(lx: &mut Lx, start: usize, (quote, escapes, doubled): (u8, bool, bool), state: u8) -> u8 {
    let (e, closed) = lx.string_end(lx.i, quote, escapes, doubled);
    lx.push(start, e, Tok::String);
    lx.i = e;
    if closed { 0 } else { state }
}

/// A PowerShell here-string ends with `"@` or `'@` at the very start of a line.
fn continue_here_string(lx: &mut Lx, state: u8) -> u8 {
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

/// A C++ raw string ends with `)`, the delimiter (its length is in the state) and `"`.
fn continue_cpp_raw(lx: &mut Lx, start: usize, state: u8) -> u8 {
    let delim_len = (state - ST_CPP_RAW) as usize;
    let b = lx.b;
    for j in lx.i..b.len() {
        if b[j] == b')' && b.get(j + delim_len + 1) == Some(&b'"') {
            lx.push(start, j + delim_len + 2, Tok::String);
            lx.i = j + delim_len + 2;
            return 0;
        }
    }
    lx.rest(Tok::String);
    state
}

/// A nested block comment; the state holds the depth (up to 15).
fn continue_nested_comment(lx: &mut Lx, start: usize, state: u8) -> u8 {
    let mut depth = (state - ST_NESTED) as i32;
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

pub(super) fn pending_state(_lx: &Lx) -> Option<u8> {
    let s = PENDING.with(|p| p.replace(0));
    if s != 0 { Some(s) } else { None }
}

/// Handles a prefixed string literal; a multi-line one leaves its state in PENDING.
pub(super) fn continue_prefix(lx: &mut Lx, sp: &Spec, s: usize) {
    let b = lx.b;
    let q = b[lx.i];
    if sp.triple_quotes && b[lx.i..].starts_with(if q == b'"' { b"\"\"\"" } else { b"'''" }) {
        let st = open_state(lx, sp, s, lx.i + 3, if q == b'"' { ST_TRIPLE_DQ } else { ST_TRIPLE_SQ });
        PENDING.with(|p| p.set(st));
        return;
    }
    if sp.multiline_dq && q == b'"' {
        let st = open_state(lx, sp, s, lx.i + 1, ST_DQ);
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
