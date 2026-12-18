//! Markdown lexer.

use super::Lx;
use crate::syntax::Tok;

const MD_FENCE_BACKTICK: u8 = 1;
const MD_FENCE_TILDE: u8 = 2;
const MD_HTML_COMMENT: u8 = 4;

pub(super) fn lex_markdown(lx: &mut Lx, state: u8) -> u8 {
    let b = lx.b;
    let t = std::str::from_utf8(b).unwrap_or("");
    let trimmed = t.trim_start();
    let ind = t.len() - trimmed.len();
    match state {
        MD_FENCE_BACKTICK | MD_FENCE_TILDE => {
            let fence = if state == MD_FENCE_BACKTICK { "```" } else { "~~~" };
            lx.rest(Tok::Code);
            return if trimmed.starts_with(fence) { 0 } else { state };
        }
        MD_HTML_COMMENT => {
            return match lx.find_from(0, b"-->") {
                Some(e) => {
                    lx.push(0, e, Tok::Comment);
                    lx.i = e;
                    md_inline(lx, e);
                    0
                }
                None => {
                    lx.rest(Tok::Comment);
                    state
                }
            };
        }
        _ => {}
    }
    if ind < 4 && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
        lx.rest(Tok::Code);
        let closed_same_line = trimmed.starts_with("```") && trimmed[3..].contains("```");
        if closed_same_line {
            return 0;
        }
        return if trimmed.starts_with("```") { MD_FENCE_BACKTICK } else { MD_FENCE_TILDE };
    }
    if ind >= 4 && !trimmed.is_empty() {
        lx.rest(Tok::Code);
        return 0;
    }
    if ind < 4 && trimmed.starts_with('#') {
        let hashes = trimmed.bytes().take_while(|&c| c == b'#').count();
        if hashes <= 6 && (trimmed.len() == hashes || trimmed.as_bytes()[hashes] == b' ') {
            lx.rest(Tok::Heading);
            return 0;
        }
    }
    let tt = trimmed.trim_end();
    if tt.len() >= 3
        && (tt.chars().all(|c| c == '-' || c == ' ') || tt.chars().all(|c| c == '*' || c == ' ') || tt.chars().all(|c| c == '_' || c == ' ') || tt.chars().all(|c| c == '='))
        && tt.chars().filter(|c| !c.is_whitespace()).count() >= 3
    {
        lx.rest(Tok::Punct);
        return 0;
    }
    lx.i = ind;
    if trimmed.starts_with('>') {
        let mut e = ind;
        while e < b.len() && (b[e] == b'>' || b[e] == b' ') {
            e += 1;
        }
        lx.push(ind, e, Tok::Keyword);
        lx.i = e;
    }
    let rest = &b[lx.i..];
    let list_len = if rest.len() >= 2 && matches!(rest[0], b'-' | b'*' | b'+') && rest[1] == b' ' {
        2
    } else {
        let d = rest.iter().take_while(|c| c.is_ascii_digit()).count();
        if d > 0 && d < 10 && rest.len() > d + 1 && matches!(rest[d], b'.' | b')') && rest[d + 1] == b' ' { d + 2 } else { 0 }
    };
    if list_len > 0 {
        let s = lx.i;
        lx.push(s, s + list_len, Tok::Keyword);
        lx.i += list_len;
        if lx.at("[ ] ") || lx.at("[x] ") || lx.at("[X] ") {
            let s = lx.i;
            lx.push(s, s + 3, Tok::Keyword);
            lx.i += 3;
        }
    }
    if lx.at("<!--") && lx.find_from(lx.i, b"-->").is_none() {
        lx.rest(Tok::Comment);
        return MD_HTML_COMMENT;
    }
    let from = lx.i;
    md_inline(lx, from);
    0
}

fn md_inline(lx: &mut Lx, from: usize) {
    let b = lx.b;
    lx.i = from;
    while lx.i < b.len() {
        let s = lx.i;
        let c = b[s];
        match c {
            b'\\' if s + 1 < b.len() && b[s + 1].is_ascii_punctuation() => {
                lx.push(s, s + 2, Tok::Escape);
                lx.i += 2;
            }
            b'`' => {
                let n = b[s..].iter().take_while(|&&c| c == b'`').count();
                let fence = vec![b'`'; n];
                match lx.find_from(s + n, &fence) {
                    Some(e) => {
                        lx.push(s, e, Tok::Code);
                        lx.i = e;
                    }
                    None => lx.i += n,
                }
            }
            b'*' | b'_' => {
                let n = b[s..].iter().take_while(|&&x| x == c).count().min(3);
                let delim = vec![c; n];
                let ok_open = s + n < b.len() && b[s + n] != b' ' && (c == b'*' || s == 0 || !b[s - 1].is_ascii_alphanumeric());
                if ok_open
                    && let Some(e) = lx.find_from(s + n, &delim)
                    && e - n > s + n
                    && b[e - n - 1] != b' '
                {
                    lx.push(s, e, Tok::Emphasis);
                    lx.i = e;
                } else {
                    lx.i += n;
                }
            }
            b'~' if lx.peek(1) == b'~' => match lx.find_from(s + 2, b"~~") {
                Some(e) => {
                    lx.push(s, e, Tok::Comment);
                    lx.i = e;
                }
                None => lx.i += 2,
            },
            b'!' | b'[' => {
                let open = if c == b'!' { s + 1 } else { s };
                if b.get(open) != Some(&b'[') {
                    lx.i += 1;
                    continue;
                }
                let Some(close) = b[open..].iter().position(|&c| c == b']').map(|p| open + p) else {
                    lx.i += 1;
                    continue;
                };
                let mut e = close + 1;
                if b.get(e) == Some(&b'(') {
                    e = b[e..].iter().position(|&c| c == b')').map(|p| e + p + 1).unwrap_or(b.len());
                } else if b.get(e) == Some(&b'[') {
                    e = b[e..].iter().position(|&c| c == b']').map(|p| e + p + 1).unwrap_or(b.len());
                } else if b.get(e) == Some(&b':') {
                    lx.push(s, e + 1, Tok::Link);
                    lx.rest(Tok::String);
                    continue;
                }
                lx.push(s, e, Tok::Link);
                lx.i = e;
            }
            b'<' => {
                let e = b[s..].iter().position(|&c| c == b'>').map(|p| s + p + 1);
                match e {
                    Some(e) if b[s + 1..e - 1].iter().all(|&c| c != b' ') && e > s + 2 => {
                        let inner = &b[s + 1..e - 1];
                        let tok = if inner.windows(3).any(|w| w == b"://") || inner.contains(&b'@') { Tok::Link } else { Tok::Tag };
                        lx.push(s, e, tok);
                        lx.i = e;
                    }
                    _ => lx.i += 1,
                }
            }
            b'h' if lx.at("http://") || lx.at("https://") => {
                let e = b[s..].iter().position(|&c| c == b' ' || c == b')' || c == b'>').map(|p| s + p).unwrap_or(b.len());
                lx.push(s, e, Tok::Link);
                lx.i = e;
            }
            _ => lx.i += 1,
        }
    }
}
