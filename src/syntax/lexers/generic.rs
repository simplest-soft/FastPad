//! The generic lexer of the C-like languages (C, C++, C#, Java, Kotlin, Go, Rust, JS/TS, Python, PowerShell, shell, SQL).

use super::continuation::*;
use super::spec::*;
use super::{Lx, is_ident, is_ident_start, is_punct};
use crate::syntax::Tok;

/// The outcome of trying one kind of token at the current position.
enum Step {
    /// Not this kind of token: try the next kind.
    NoMatch,
    /// A token was coloured: go on with the rest of the line.
    Next,
    /// The line ends in this state (0: the line is done).
    Done(u8),
}

/// Returns from the caller unless `step` is `NoMatch`.
macro_rules! attempt {
    ($step:expr) => {
        match $step {
            Step::NoMatch => {}
            step => return step,
        }
    };
}

pub(super) fn lex_generic(lx: &mut Lx, sp: Spec, mut state: u8) -> u8 {
    if state != 0 {
        state = continue_state(lx, &sp, state);
        if state != 0 {
            return state;
        }
    }
    while lx.i < lx.len() {
        let (c, s) = (lx.b[lx.i], lx.i);
        if c == b' ' || c == b'\t' {
            lx.i += 1;
            continue;
        }
        match lex_token(lx, &sp, c, s) {
            Step::NoMatch => lx.i += 1,
            Step::Next => {}
            Step::Done(st) => return st,
        }
    }
    0
}

/// Tries every kind of token at `s` (whose byte is `c`), in order of precedence.
/// This runs for every token of every highlighted line: the small functions of this file are
/// `#[inline(always)]` (without it, lexing C-like languages was about 15% slower).
#[inline(always)]
fn lex_token(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    attempt!(try_comment(lx, sp, s));
    attempt!(try_preproc(lx, sp, c, s));
    attempt!(try_ps_here_string(lx, sp, c, s));
    attempt!(try_cs_verbatim(lx, sp, c, s));
    attempt!(try_rust_raw_string(lx, sp, c, s));
    attempt!(try_cpp_raw_string(lx, sp, c, s));
    attempt!(try_triple_quotes(lx, sp, c, s));
    attempt!(try_double_quoted(lx, sp, c, s));
    attempt!(try_single_quoted(lx, sp, c, s));
    attempt!(try_backtick(lx, sp, c, s));
    attempt!(try_number(lx, c, s));
    attempt!(try_dollar_variable(lx, sp, c, s));
    attempt!(try_decorator(lx, sp, c, s));
    attempt!(try_dash_parameter(lx, sp, c, s));
    attempt!(try_identifier(lx, sp, c, s));
    try_punct(lx, sp, c, s)
}

/// Colours `s..e` as `tok` and moves past it.
#[inline(always)]
fn emit(lx: &mut Lx, s: usize, e: usize, tok: Tok) -> Step {
    lx.push(s, e, tok);
    lx.i = e;
    Step::Next
}

/// Enters a multi-line construct whose body starts at `body`: scans it with `state` and
/// colours it from `s`.
#[inline(always)]
fn enter_state(lx: &mut Lx, sp: &Spec, s: usize, body: usize, state: u8) -> Step {
    match open_state(lx, sp, s, body, state) {
        0 => Step::Next,
        st => Step::Done(st),
    }
}

/// Whether the byte before `s` does not continue a word.
#[inline(always)]
fn at_word_start(b: &[u8], s: usize) -> bool {
    s == 0 || !is_ident(b[s - 1])
}

#[inline(always)]
fn only_blanks(b: &[u8]) -> bool {
    b.iter().all(|c| *c == b' ' || *c == b'\t')
}

#[inline(always)]
fn word(b: &[u8], s: usize, e: usize) -> &str {
    std::str::from_utf8(&b[s..e]).unwrap_or("")
}

/// Line comments, PowerShell `<# #>` and block comments (nested where the language allows).
#[inline(always)]
fn try_comment(lx: &mut Lx, sp: &Spec, s: usize) -> Step {
    if sp.line_comments.iter().any(|p| lx.at(p)) {
        lx.rest(Tok::Comment);
        return Step::Done(0);
    }
    if sp.ps_block_comment && lx.at("<#") {
        return enter_state(lx, sp, s, s + 2, ST_PS_COMMENT);
    }
    match sp.block_comment {
        Some((open, _)) if lx.at(open) => enter_state(lx, sp, s, s + open.len(), if sp.nested_comments { ST_NESTED + 1 } else { ST_BLOCK }),
        _ => Step::NoMatch,
    }
}

/// A `#` directive first on its line: its name plus the rest of the line (strings inside
/// are fine as preproc).
#[inline(always)]
fn try_preproc(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    let b = lx.b;
    if !(sp.preproc_hash && c == b'#' && only_blanks(&b[..s])) {
        return Step::NoMatch;
    }
    let mut e = s + 1;
    while e < b.len() && b[e] == b' ' {
        e += 1;
    }
    let e = lx.ident_end(e);
    emit(lx, s, e, Tok::Preproc)
}

/// A PowerShell here-string opener `@"` or `@'` ending its line.
#[inline(always)]
fn try_ps_here_string(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    let quote = lx.peek(1);
    if !(sp.ps_here && c == b'@' && (quote == b'"' || quote == b'\'') && only_blanks(&lx.b[s + 2..])) {
        return Step::NoMatch;
    }
    lx.rest(Tok::String);
    Step::Done(if quote == b'"' { ST_HERE_DQ } else { ST_HERE_SQ })
}

/// C# verbatim strings: `@"`, `$@"`, `@$"`.
#[inline(always)]
fn try_cs_verbatim(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if !(sp.cs_verbatim && (lx.at("@\"") || lx.at("$@\"") || lx.at("@$\""))) {
        return Step::NoMatch;
    }
    let opener = if c == b'@' && lx.peek(1) == b'"' { 2 } else { 3 };
    enter_state(lx, sp, s, s + opener, ST_VERBATIM)
}

/// Rust raw strings `r"`, `r#"`, `br##"` (the state remembers the number of hashes).
#[inline(always)]
fn try_rust_raw_string(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if !(sp.rust_raw && (c == b'r' || (c == b'b' && lx.peek(1) == b'r'))) {
        return Step::NoMatch;
    }
    let b = lx.b;
    let mut j = s + if c == b'b' { 2 } else { 1 };
    let mut hashes = 0;
    while j < b.len() && b[j] == b'#' {
        hashes += 1;
        j += 1;
    }
    if j < b.len() && b[j] == b'"' && (hashes > 0 || j == s + 1 || j == s + 2) && at_word_start(b, s) {
        return enter_state(lx, sp, s, j + 1, ST_RUST_RAW + hashes.min(15) as u8);
    }
    Step::NoMatch
}

/// C++ raw strings `R"delim(`, with an optional `L`, `u` or `U` prefix (the state remembers
/// the delimiter length).
#[inline(always)]
fn try_cpp_raw_string(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if !(sp.cpp_raw && (c == b'R' || ((c == b'L' || c == b'u' || c == b'U') && lx.peek(1) == b'R'))) {
        return Step::NoMatch;
    }
    let b = lx.b;
    let r = if c == b'R' { s } else { s + 1 };
    if b.get(r + 1) == Some(&b'"')
        && let Some(p) = b[r + 2..].iter().position(|&c| c == b'(')
        && p <= 16
    {
        return enter_state(lx, sp, s, r + 3 + p, ST_CPP_RAW + p.min(15) as u8);
    }
    Step::NoMatch
}

#[inline(always)]
fn try_triple_quotes(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if !(sp.triple_quotes && (lx.at("\"\"\"") || (!sp.triple_dq_only && lx.at("'''")))) {
        return Step::NoMatch;
    }
    enter_state(lx, sp, s, s + 3, if c == b'"' { ST_TRIPLE_DQ } else { ST_TRIPLE_SQ })
}

#[inline(always)]
fn try_double_quoted(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if c != b'"' {
        return Step::NoMatch;
    }
    if sp.multiline_dq {
        return enter_state(lx, sp, s, s + 1, ST_DQ);
    }
    let (e, _) = lx.string_end(s + 1, b'"', true, false);
    emit(lx, s, e, Tok::String)
}

/// Single-quoted strings or chars; in Rust, a quote without a closing one is a lifetime.
#[inline(always)]
fn try_single_quoted(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if c != b'\'' {
        return Step::NoMatch;
    }
    if sp.rust_lifetimes {
        return match rust_char_end(lx, s) {
            Some(e) => emit(lx, s, e, Tok::String),
            None => {
                let e = lx.ident_end(s + 1).max(s + 1);
                emit(lx, s, e, Tok::Variable)
            }
        };
    }
    let (e, _) = lx.string_end(s + 1, b'\'', !sp.sq_doubled, sp.sq_doubled);
    emit(lx, s, e, Tok::String)
}

/// The end of a Rust char literal at `s` (`'a'`, `'\n'`), or None for a lifetime (`'a`).
fn rust_char_end(lx: &Lx, s: usize) -> Option<usize> {
    let b = lx.b;
    if lx.peek(1) == b'\\' {
        return b[s + 2..].iter().position(|&c| c == b'\'').map(|p| s + 3 + p);
    }
    let ch_len = std::str::from_utf8(&b[s + 1..]).ok().and_then(|t| t.chars().next()).map(|c| c.len_utf8()).unwrap_or(1);
    (b.get(s + 1 + ch_len) == Some(&b'\'')).then_some(s + 2 + ch_len)
}

#[inline(always)]
fn try_backtick(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if !(c == b'`' && sp.backtick_multiline) {
        return Step::NoMatch;
    }
    enter_state(lx, sp, s, s + 1, ST_BACKTICK)
}

#[inline(always)]
fn try_number(lx: &mut Lx, c: u8, s: usize) -> Step {
    if !(c.is_ascii_digit() || (c == b'.' && lx.peek(1).is_ascii_digit() && at_word_start(lx.b, s))) {
        return Step::NoMatch;
    }
    let e = lx.number_end(s);
    emit(lx, s, e, Tok::Number)
}

/// `$name`, `${...}`, and PowerShell scoped variables (`$env:Path`, `$script:x`).
#[inline(always)]
fn try_dollar_variable(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if !(sp.dollar_vars && c == b'$') {
        return Step::NoMatch;
    }
    let b = lx.b;
    let e = if lx.peek(1) == b'{' {
        b[s..].iter().position(|&c| c == b'}').map(|p| s + p + 1).unwrap_or(b.len())
    } else {
        let mut e = lx.ident_end(s + 1);
        if sp.dash_params && e < b.len() && b[e] == b':' && lx.ident_end(e + 1) > e + 1 {
            e = lx.ident_end(e + 1);
        }
        e.max(s + 1)
    };
    let tok = if in_list(sp.constants, word(b, s, e), true) { Tok::Constant } else { Tok::Variable };
    emit(lx, s, e, tok)
}

/// `@name` or `@a.b.c`.
#[inline(always)]
fn try_decorator(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if !(sp.decorators && c == b'@' && lx.peek(1) != 0 && is_ident_start(lx.peek(1))) {
        return Step::NoMatch;
    }
    let b = lx.b;
    let mut e = lx.ident_end(s + 1);
    while e < b.len() && b[e] == b'.' && e + 1 < b.len() && is_ident_start(b[e + 1]) {
        e = lx.ident_end(e + 1);
    }
    emit(lx, s, e, Tok::Attribute)
}

/// PowerShell `-Parameter` (or `-operator`, a keyword) after a blank or `(`.
#[inline(always)]
fn try_dash_parameter(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    let b = lx.b;
    if !(sp.dash_params && c == b'-' && is_ident_start(lx.peek(1)) && (s == 0 || matches!(b[s - 1], b' ' | b'\t' | b'('))) {
        return Step::NoMatch;
    }
    let e = lx.ident_end(s + 1);
    let tok = if in_list(sp.keywords, word(b, s, e), true) { Tok::Keyword } else { Tok::Attribute };
    emit(lx, s, e, tok)
}

/// A word: a string prefix, a Verb-Noun cmdlet, a keyword, type or constant, a macro or a
/// function call.
#[inline(always)]
fn try_identifier(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if !is_ident_start(c) {
        return Step::NoMatch;
    }
    let b = lx.b;
    let e = lx.ident_end(s);
    let w = word(b, s, e);
    if is_string_prefix(sp, b, e, w) {
        lx.i = e;
        continue_prefix(lx, sp, s);
        return pending_state(lx).map_or(Step::Next, Step::Done);
    }
    if let Some(end) = cmdlet_end(lx, sp, e, w) {
        return emit(lx, s, end, Tok::Function);
    }
    let (tok, e) = classify_word(lx, sp, w, e);
    emit(lx, s, e, tok)
}

/// String prefixes: r"..", b'..', f"..", L"..", u8"..". (In Rust, only `b` before a quote:
/// `'` otherwise starts a lifetime.)
#[inline(always)]
fn is_string_prefix(sp: &Spec, b: &[u8], e: usize, w: &str) -> bool {
    e < b.len() && (b[e] == b'"' || b[e] == b'\'') && sp.string_prefixes.contains(&w) && !(sp.rust_lifetimes && b[e] == b'\'' && w != "b")
}

/// The end of a PowerShell Verb-Noun cmdlet whose verb `w` ends at `e`.
#[inline(always)]
fn cmdlet_end(lx: &Lx, sp: &Spec, e: usize, w: &str) -> Option<usize> {
    let b = lx.b;
    if !(sp.dash_params && e < b.len() && b[e] == b'-' && w.chars().next().is_some_and(|c| c.is_ascii_uppercase())) {
        return None;
    }
    let noun_end = lx.ident_end(e + 1);
    (noun_end > e + 1).then_some(noun_end)
}

/// The token of word `w` ending at `e`, and where the token ends (past the `!` of a macro).
#[inline(always)]
fn classify_word(lx: &Lx, sp: &Spec, w: &str, e: usize) -> (Tok, usize) {
    let b = lx.b;
    if in_list(sp.keywords, w, sp.case_insensitive) {
        (Tok::Keyword, e)
    } else if in_list(sp.types, w, sp.case_insensitive) {
        (Tok::Type, e)
    } else if in_list(sp.constants, w, sp.case_insensitive) {
        (Tok::Constant, e)
    } else if sp.macros_bang && b.get(e) == Some(&b'!') && b.get(e + 1) != Some(&b'=') {
        (Tok::Function, e + 1)
    } else {
        let mut j = e;
        while j < b.len() && b[j] == b' ' {
            j += 1;
        }
        (if j < b.len() && b[j] == b'(' { Tok::Function } else { Tok::Normal }, e)
    }
}

/// A run of operator characters, stopping before a line comment.
#[inline(always)]
fn try_punct(lx: &mut Lx, sp: &Spec, c: u8, s: usize) -> Step {
    if !is_punct(c) {
        return Step::NoMatch;
    }
    let b = lx.b;
    let mut e = s + 1;
    while e < b.len() && is_punct(b[e]) && !sp.line_comments.iter().any(|p| b[e..].starts_with(p.as_bytes())) {
        e += 1;
    }
    emit(lx, s, e, Tok::Punct)
}
