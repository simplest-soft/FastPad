//! XML and HTML lexer, with embedded scripts and styles.

use super::{Lx, is_ident, is_ident_start, lex_line};
use crate::syntax::{Lang, Span, Tok};
use std::ops::ControlFlow;

const M_COMMENT: u8 = 1;
const M_TAG: u8 = 2;
const M_ATTR_DQ: u8 = 3;
const M_ATTR_SQ: u8 = 4;
const M_CDATA: u8 = 5;
const M_SCRIPT: u8 = 0x80;
const M_STYLE: u8 = 0x40;

pub(super) fn lex_markup(lx: &mut Lx, state: u8, html: bool) -> u8 {
    let mut st = state & 0x3F;
    if html && state & (M_SCRIPT | M_STYLE) != 0 {
        match continue_embedded(lx, state) {
            Some(open) => return open,
            None => st = 0,
        }
    }
    while lx.i < lx.len() {
        st = match st {
            M_COMMENT => close_or_rest(lx, b"-->", Tok::Comment, st),
            M_CDATA => close_or_rest(lx, b"]]>", Tok::String, st),
            M_ATTR_DQ | M_ATTR_SQ => attribute_value(lx, st),
            M_TAG => match inside_tag(lx, html) {
                ControlFlow::Continue(st) => st,
                ControlFlow::Break(end_state) => return end_state,
            },
            _ => text_content(lx),
        };
    }
    st
}

/// Colours through `end` (back to text, state 0), or to the end of the line (still `state`).
fn close_or_rest(lx: &mut Lx, end: &[u8], tok: Tok, state: u8) -> u8 {
    match lx.find_from(lx.i, end) {
        Some(e) => {
            let s = lx.i;
            lx.push(s, e, tok);
            lx.i = e;
            0
        }
        None => {
            lx.rest(tok);
            state
        }
    }
}

/// The rest of a quoted attribute value; back inside the tag once closed.
fn attribute_value(lx: &mut Lx, state: u8) -> u8 {
    let s = lx.i;
    let quote = if state == M_ATTR_DQ { b'"' } else { b'\'' };
    let (e, closed) = lx.string_end(s, quote, false, false);
    lx.push(s, e, Tok::String);
    lx.i = e;
    if closed { M_TAG } else { state }
}

/// Inside a tag: its end, attribute names, `=` and quoted values. Breaks with the line's end
/// state when a `<script>` or `<style>` tag ends (the rest of the line is lexed already).
fn inside_tag(lx: &mut Lx, html: bool) -> ControlFlow<u8, u8> {
    let (b, s) = (lx.b, lx.i);
    let c = b[s];
    if c == b'>' || lx.at("/>") || lx.at("?>") {
        return end_tag(lx, html);
    }
    match c {
        b'"' | b'\'' => {
            lx.i += 1;
            lx.push(s, s + 1, Tok::String);
            return ControlFlow::Continue(if c == b'"' { M_ATTR_DQ } else { M_ATTR_SQ });
        }
        _ if is_ident_start(c) => {
            let e = name_end(b, s);
            lx.push(s, e, Tok::Attribute);
            lx.i = e;
        }
        b'=' => {
            lx.push(s, s + 1, Tok::Punct);
            lx.i += 1;
        }
        _ => lx.i += 1,
    }
    ControlFlow::Continue(M_TAG)
}

/// `>`, `/>` or `?>`; after `<script>` or `<style>` the rest of the line is embedded code.
fn end_tag(lx: &mut Lx, html: bool) -> ControlFlow<u8, u8> {
    let (b, s) = (lx.b, lx.i);
    let opened = b[s] == b'>';
    let e = if opened { s + 1 } else { s + 2 };
    lx.push(s, e, Tok::Tag);
    lx.i = e;
    if html
        && opened
        && let Some(mode) = embedded_mode(&b[..s])
    {
        return ControlFlow::Break(lex_markup_embedded(lx, e, mode));
    }
    ControlFlow::Continue(0)
}

/// M_SCRIPT or M_STYLE when the tag ending after `before` is `<script` or `<style`.
fn embedded_mode(before: &[u8]) -> Option<u8> {
    let before = std::str::from_utf8(before).unwrap_or("").to_ascii_lowercase();
    let p = before.rfind('<')?;
    let name: String = before[p + 1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    match name.as_str() {
        "script" => Some(M_SCRIPT),
        "style" => Some(M_STYLE),
        _ => None,
    }
}

/// The end of a tag or attribute name (`-`, `:` and `.` included).
fn name_end(b: &[u8], from: usize) -> usize {
    let mut e = from;
    while e < b.len() && (is_ident(b[e]) || b[e] == b'-' || b[e] == b':' || b[e] == b'.') {
        e += 1;
    }
    e
}

/// Text content: comment and CDATA openers, tag starts and entities. Returns the new state.
fn text_content(lx: &mut Lx) -> u8 {
    let (b, s) = (lx.b, lx.i);
    let c = b[s];
    if lx.at("<!--") {
        lx.i += 4;
        lx.push(s, s + 4, Tok::Comment);
        return M_COMMENT;
    }
    if lx.at("<![CDATA[") {
        lx.i += 9;
        lx.push(s, s + 9, Tok::Keyword);
        return M_CDATA;
    }
    if c == b'<' && (lx.peek(1) == b'/' || lx.peek(1) == b'?' || lx.peek(1) == b'!' || is_ident_start(lx.peek(1))) {
        let e = name_end(b, if matches!(b[s + 1], b'/' | b'?' | b'!') { s + 2 } else { s + 1 });
        lx.push(s, e, Tok::Tag);
        lx.i = e;
        return M_TAG;
    }
    if c == b'&' {
        let e = b[s..].iter().take(12).position(|&c| c == b';').map(|p| s + p + 1).unwrap_or(s + 1);
        lx.push(s, e, Tok::Escape);
        lx.i = e;
    } else {
        lx.i += 1;
    }
    0
}

/// Embedded script or style continued from the previous line. None when its closing tag is
/// on this line (lx.i is moved to it); otherwise the state for the next line.
fn continue_embedded(lx: &mut Lx, state: u8) -> Option<u8> {
    let mode = if state & M_SCRIPT != 0 { M_SCRIPT } else { M_STYLE };
    match lex_embedded(lx, 0, mode, state & 0x3F) {
        (None, sub) => Some((state & 0xC0) | (sub & 0x3F)),
        (Some(close), _) => {
            lx.i = close;
            None
        }
    }
}

/// Embedded script or style starting at `from`; HTML goes on after its closing tag.
fn lex_markup_embedded(lx: &mut Lx, from: usize, mode: u8) -> u8 {
    match lex_embedded(lx, from, mode, 0) {
        (None, sub) => mode | (sub & 0x3F),
        (Some(close), _) => {
            let b = lx.b;
            let st = lex_shifted(lx, Lang::Html, std::str::from_utf8(&b[close..]).unwrap_or(""), 0, close);
            lx.i = b.len();
            st
        }
    }
}

/// Lexes from `from` up to the closing tag with the JS or CSS lexer (starting in `sub`).
/// Returns where the closing tag starts, if it is on this line, and the sub-lexer's state.
fn lex_embedded(lx: &mut Lx, from: usize, mode: u8, sub: u8) -> (Option<usize>, u8) {
    let b = lx.b;
    let rest = &b[from..];
    let close = if mode == M_SCRIPT { "</script" } else { "</style" };
    let lower: Vec<u8> = rest.to_ascii_lowercase();
    let end = lower.windows(close.len()).position(|w| w == close.as_bytes());
    let seg = std::str::from_utf8(&rest[..end.unwrap_or(rest.len())]).unwrap_or("");
    let lang = if mode == M_SCRIPT { Lang::JavaScript } else { Lang::Css };
    let sub = lex_shifted(lx, lang, seg, sub, from);
    (end.map(|p| from + p), sub)
}

/// Lexes `text` (which starts at byte `offset` of the line) with another language.
fn lex_shifted(lx: &mut Lx, lang: Lang, text: &str, state: u8, offset: usize) -> u8 {
    let mut spans = Vec::new();
    let st = lex_line(lang, text, state, &mut spans);
    let shift = offset as u32;
    lx.out.extend(spans.into_iter().map(|sp| Span { start: sp.start + shift, end: sp.end + shift, tok: sp.tok }));
    st
}
