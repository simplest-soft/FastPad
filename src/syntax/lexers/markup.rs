//! XML and HTML lexer, with embedded scripts and styles.

use super::{Lx, is_ident, is_ident_start, lex_line};
use crate::syntax::{Lang, Span, Tok};

const M_COMMENT: u8 = 1;
const M_TAG: u8 = 2;
const M_ATTR_DQ: u8 = 3;
const M_ATTR_SQ: u8 = 4;
const M_CDATA: u8 = 5;
const M_SCRIPT: u8 = 0x80;
const M_STYLE: u8 = 0x40;

pub(super) fn lex_markup(lx: &mut Lx, mut state: u8, html: bool) -> u8 {
    let b = lx.b;
    // Embedded script/style: lex until the closing tag with the JS/CSS lexer.
    if html && state & (M_SCRIPT | M_STYLE) != 0 {
        let script = state & M_SCRIPT != 0;
        let close = if script { "</script" } else { "</style" };
        let lower: Vec<u8> = b.to_ascii_lowercase();
        let end = lower.windows(close.len()).position(|w| w == close.as_bytes());
        let seg_end = end.unwrap_or(b.len());
        let seg = std::str::from_utf8(&b[..seg_end]).unwrap_or("");
        let sub = state & 0x3F;
        let mut spans = Vec::new();
        let new_sub = lex_line(if script { Lang::JavaScript } else { Lang::Css }, seg, sub, &mut spans);
        lx.out.extend(spans);
        match end {
            None => return (state & 0xC0) | (new_sub & 0x3F),
            Some(p) => {
                lx.i = p;
                state = 0;
            }
        }
    }
    let mut st = state & 0x3F;
    while lx.i < b.len() {
        let s = lx.i;
        match st {
            M_COMMENT => {
                match lx.find_from(s, b"-->") {
                    Some(e) => {
                        lx.push(s, e, Tok::Comment);
                        lx.i = e;
                        st = 0;
                    }
                    None => {
                        lx.rest(Tok::Comment);
                    }
                }
                continue;
            }
            M_CDATA => {
                match lx.find_from(s, b"]]>") {
                    Some(e) => {
                        lx.push(s, e, Tok::String);
                        lx.i = e;
                        st = 0;
                    }
                    None => lx.rest(Tok::String),
                }
                continue;
            }
            M_ATTR_DQ | M_ATTR_SQ => {
                let q = if st == M_ATTR_DQ { b'"' } else { b'\'' };
                let (e, closed) = lx.string_end(s, q, false, false);
                lx.push(s, e, Tok::String);
                lx.i = e;
                st = if closed { M_TAG } else { st };
                continue;
            }
            M_TAG => {
                let c = b[s];
                if c == b'>' || lx.at("/>") || lx.at("?>") {
                    let e = if c == b'>' { s + 1 } else { s + 2 };
                    lx.push(s, e, Tok::Tag);
                    lx.i = e;
                    st = 0;
                    if html {
                        // Entering <script> or <style>?
                        let before = std::str::from_utf8(&b[..s]).unwrap_or("").to_ascii_lowercase();
                        if let Some(p) = before.rfind('<') {
                            let name: String = before[p + 1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
                            if c == b'>' && (name == "script" || name == "style") {
                                let mode = if name == "script" { M_SCRIPT } else { M_STYLE };
                                return lex_markup_embedded(lx, e, mode);
                            }
                        }
                    }
                } else if c == b'"' {
                    lx.i += 1;
                    st = M_ATTR_DQ;
                    lx.push(s, s + 1, Tok::String);
                } else if c == b'\'' {
                    lx.i += 1;
                    st = M_ATTR_SQ;
                    lx.push(s, s + 1, Tok::String);
                } else if is_ident_start(c) {
                    let mut e = s;
                    while e < b.len() && (is_ident(b[e]) || b[e] == b'-' || b[e] == b':' || b[e] == b'.') {
                        e += 1;
                    }
                    lx.push(s, e, Tok::Attribute);
                    lx.i = e;
                } else if c == b'=' {
                    lx.push(s, s + 1, Tok::Punct);
                    lx.i += 1;
                } else {
                    lx.i += 1;
                }
                continue;
            }
            _ => {}
        }
        // Text content.
        let c = b[s];
        if lx.at("<!--") {
            lx.i += 4;
            st = M_COMMENT;
            lx.push(s, s + 4, Tok::Comment);
        } else if lx.at("<![CDATA[") {
            lx.i += 9;
            st = M_CDATA;
            lx.push(s, s + 9, Tok::Keyword);
        } else if c == b'<' && (lx.peek(1) == b'/' || lx.peek(1) == b'?' || lx.peek(1) == b'!' || is_ident_start(lx.peek(1))) {
            let mut e = s + 1;
            if matches!(b[e], b'/' | b'?' | b'!') {
                e += 1;
            }
            while e < b.len() && (is_ident(b[e]) || b[e] == b'-' || b[e] == b':' || b[e] == b'.') {
                e += 1;
            }
            lx.push(s, e, Tok::Tag);
            lx.i = e;
            st = M_TAG;
        } else if c == b'&' {
            let e = b[s..].iter().take(12).position(|&c| c == b';').map(|p| s + p + 1).unwrap_or(s + 1);
            lx.push(s, e, Tok::Escape);
            lx.i = e;
        } else {
            lx.i += 1;
        }
    }
    st
}

fn lex_markup_embedded(lx: &mut Lx, from: usize, mode: u8) -> u8 {
    let b = lx.b;
    let rest = &b[from..];
    let close = if mode == M_SCRIPT { "</script" } else { "</style" };
    let lower: Vec<u8> = rest.to_ascii_lowercase();
    let end = lower.windows(close.len()).position(|w| w == close.as_bytes());
    let seg_end = end.unwrap_or(rest.len());
    let seg = std::str::from_utf8(&rest[..seg_end]).unwrap_or("");
    let mut spans = Vec::new();
    let sub = lex_line(if mode == M_SCRIPT { Lang::JavaScript } else { Lang::Css }, seg, 0, &mut spans);
    for sp in spans {
        lx.out.push(Span { start: sp.start + from as u32, end: sp.end + from as u32, tok: sp.tok });
    }
    match end {
        None => mode | (sub & 0x3F),
        Some(p) => {
            // Continue HTML after the embedded part.
            let mut out2 = Vec::new();
            let tail = std::str::from_utf8(&rest[p..]).unwrap_or("");
            let st = lex_line(Lang::Html, tail, 0, &mut out2);
            for sp in out2 {
                lx.out.push(Span { start: sp.start + (from + p) as u32, end: sp.end + (from + p) as u32, tok: sp.tok });
            }
            lx.i = b.len();
            st
        }
    }
}
