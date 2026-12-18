//! The generic lexer of the C-like languages (C, C++, C#, Java, Kotlin, Go, Rust, JS/TS, Python, PowerShell, shell, SQL).

use super::continuation::*;
use super::spec::*;
use super::{Lx, is_ident, is_ident_start, is_punct};
use crate::syntax::Tok;

pub(super) fn lex_generic(lx: &mut Lx, sp: Spec, mut state: u8) -> u8 {
    if state != 0 {
        state = continue_state(lx, &sp, state);
        if state != 0 {
            return state;
        }
    }
    let b = lx.b;
    while lx.i < b.len() {
        let c = b[lx.i];
        let s = lx.i;
        if c == b' ' || c == b'\t' {
            lx.i += 1;
            continue;
        }
        if sp.line_comments.iter().any(|p| lx.at(p)) {
            lx.rest(Tok::Comment);
            break;
        }
        if sp.ps_block_comment && lx.at("<#") {
            lx.i += 2;
            let st = continue_state(lx, &sp, ST_PS_COMMENT);
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if let Some((open, _)) = sp.block_comment
            && lx.at(open)
        {
            lx.i += open.len();
            let st = if sp.nested_comments { continue_state(lx, &sp, ST_NESTED + 1) } else { continue_state(lx, &sp, ST_BLOCK) };
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if sp.preproc_hash && c == b'#' && b[..s].iter().all(|c| *c == b' ' || *c == b'\t') {
            // Directive name plus the rest of the line (strings inside are fine as preproc).
            let mut e = s + 1;
            while e < b.len() && (b[e] == b' ') {
                e += 1;
            }
            let e = lx.ident_end(e);
            lx.push(s, e, Tok::Preproc);
            lx.i = e;
            continue;
        }
        if sp.ps_here && c == b'@' && (lx.peek(1) == b'"' || lx.peek(1) == b'\'') && b[s + 2..].iter().all(|c| *c == b' ' || *c == b'\t') {
            let st = if lx.peek(1) == b'"' { ST_HERE_DQ } else { ST_HERE_SQ };
            lx.rest(Tok::String);
            return st;
        }
        if sp.cs_verbatim && (lx.at("@\"") || lx.at("$@\"") || lx.at("@$\"")) {
            lx.i += if c == b'@' && lx.peek(1) == b'"' { 2 } else { 3 };
            let st = continue_state(lx, &sp, ST_VERBATIM);
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if sp.rust_raw && (c == b'r' || (c == b'b' && lx.peek(1) == b'r')) {
            let mut j = s + if c == b'b' { 2 } else { 1 };
            let mut hashes = 0;
            while j < b.len() && b[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < b.len() && b[j] == b'"' && (hashes > 0 || j == s + 1 || j == s + 2) && (s == 0 || !is_ident(b[s - 1])) {
                lx.i = j + 1;
                let st = continue_state(lx, &sp, ST_RUST_RAW + hashes.min(15) as u8);
                fix_start(lx, s);
                if st != 0 {
                    return st;
                }
                continue;
            }
        }
        if sp.cpp_raw && (c == b'R' || ((c == b'L' || c == b'u' || c == b'U') && lx.peek(1) == b'R')) {
            let r = if c == b'R' { s } else { s + 1 };
            if b.get(r + 1) == Some(&b'"')
                && let Some(p) = b[r + 2..].iter().position(|&c| c == b'(')
                && p <= 16
            {
                lx.i = r + 3 + p;
                let st = continue_state(lx, &sp, ST_CPP_RAW + p.min(15) as u8);
                fix_start(lx, s);
                if st != 0 {
                    return st;
                }
                continue;
            }
        }
        if sp.triple_quotes && (lx.at("\"\"\"") || (!sp.triple_dq_only && lx.at("'''"))) {
            let st0 = if c == b'"' { ST_TRIPLE_DQ } else { ST_TRIPLE_SQ };
            lx.i += 3;
            let st = continue_state(lx, &sp, st0);
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if c == b'"' {
            if sp.multiline_dq {
                lx.i += 1;
                let st = continue_state(lx, &sp, ST_DQ);
                fix_start(lx, s);
                if st != 0 {
                    return st;
                }
            } else {
                let (e, _) = lx.string_end(s + 1, b'"', true, false);
                lx.push(s, e, Tok::String);
                lx.i = e;
            }
            continue;
        }
        if c == b'\'' {
            if sp.rust_lifetimes {
                // 'a' or '\n' is a char; 'a (no closing quote) is a lifetime.
                let close = if lx.peek(1) == b'\\' {
                    b[s + 2..].iter().position(|&c| c == b'\'').map(|p| s + 3 + p)
                } else {
                    let ch_len = std::str::from_utf8(&b[s + 1..]).ok().and_then(|t| t.chars().next()).map(|c| c.len_utf8()).unwrap_or(1);
                    if b.get(s + 1 + ch_len) == Some(&b'\'') { Some(s + 2 + ch_len) } else { None }
                };
                match close {
                    Some(e) => {
                        lx.push(s, e, Tok::String);
                        lx.i = e;
                    }
                    None => {
                        let e = lx.ident_end(s + 1);
                        lx.push(s, e.max(s + 1), Tok::Variable);
                        lx.i = e.max(s + 1);
                    }
                }
                continue;
            }
            // Every other generic language has single-quoted strings or chars.
            let (e, _) = lx.string_end(s + 1, b'\'', !sp.sq_doubled, sp.sq_doubled);
            lx.push(s, e, Tok::String);
            lx.i = e;
            continue;
        }
        if c == b'`' && sp.backtick_multiline {
            lx.i += 1;
            let st = continue_state(lx, &sp, ST_BACKTICK);
            fix_start(lx, s);
            if st != 0 {
                return st;
            }
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && lx.peek(1).is_ascii_digit() && (s == 0 || !is_ident(b[s - 1]))) {
            let e = lx.number_end(s);
            lx.push(s, e, Tok::Number);
            lx.i = e;
            continue;
        }
        if sp.dollar_vars && c == b'$' {
            let e = if lx.peek(1) == b'{' {
                b[s..].iter().position(|&c| c == b'}').map(|p| s + p + 1).unwrap_or(b.len())
            } else {
                let mut e = lx.ident_end(s + 1);
                if sp.dash_params {
                    // $env:Path, $script:x
                    if e < b.len() && b[e] == b':' && lx.ident_end(e + 1) > e + 1 {
                        e = lx.ident_end(e + 1);
                    }
                }
                e.max(s + 1)
            };
            let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
            let tok = if in_list(sp.constants, w, true) { Tok::Constant } else { Tok::Variable };
            lx.push(s, e, tok);
            lx.i = e;
            continue;
        }
        if sp.decorators && c == b'@' && lx.peek(1) != 0 && is_ident_start(lx.peek(1)) {
            let mut e = lx.ident_end(s + 1);
            while e < b.len() && b[e] == b'.' && e + 1 < b.len() && is_ident_start(b[e + 1]) {
                e = lx.ident_end(e + 1);
            }
            lx.push(s, e, Tok::Attribute);
            lx.i = e;
            continue;
        }
        if sp.dash_params && c == b'-' && is_ident_start(lx.peek(1)) && (s == 0 || matches!(b[s - 1], b' ' | b'\t' | b'(')) {
            let e = lx.ident_end(s + 1);
            let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
            lx.push(s, e, if in_list(sp.keywords, w, true) { Tok::Keyword } else { Tok::Attribute });
            lx.i = e;
            continue;
        }
        if is_ident_start(c) {
            let mut e = lx.ident_end(s);
            let w = std::str::from_utf8(&b[s..e]).unwrap_or("");
            // String prefixes: r"..", b'..', f"..", L"..", u8"..".
            if e < b.len() && (b[e] == b'"' || b[e] == b'\'') && sp.string_prefixes.contains(&w) && !(sp.rust_lifetimes && b[e] == b'\'' && w != "b") {
                lx.i = e;
                continue_prefix(lx, &sp, s);
                if let Some(st) = pending_state(lx) {
                    return st;
                }
                continue;
            }
            if sp.dash_params && e < b.len() && b[e] == b'-' && w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                // Verb-Noun cmdlet.
                let e2 = lx.ident_end(e + 1);
                if e2 > e + 1 {
                    lx.push(s, e2, Tok::Function);
                    lx.i = e2;
                    continue;
                }
            }
            let tok = if in_list(sp.keywords, w, sp.case_insensitive) {
                Tok::Keyword
            } else if in_list(sp.types, w, sp.case_insensitive) {
                Tok::Type
            } else if in_list(sp.constants, w, sp.case_insensitive) {
                Tok::Constant
            } else {
                let mut j = e;
                if sp.macros_bang && j < b.len() && b[j] == b'!' && b.get(j + 1) != Some(&b'=') {
                    e += 1;
                    j = e;
                    lx.push(s, e, Tok::Function);
                    lx.i = e;
                    let _ = j;
                    continue;
                }
                while j < b.len() && b[j] == b' ' {
                    j += 1;
                }
                if j < b.len() && b[j] == b'(' { Tok::Function } else { Tok::Normal }
            };
            lx.push(s, e, tok);
            lx.i = e;
            continue;
        }
        if is_punct(c) {
            let mut e = s + 1;
            while e < b.len() && is_punct(b[e]) && !sp.line_comments.iter().any(|p| b[e..].starts_with(p.as_bytes())) {
                e += 1;
            }
            lx.push(s, e, Tok::Punct);
            lx.i = e;
            continue;
        }
        lx.i += 1;
    }
    0
}
