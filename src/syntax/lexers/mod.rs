//! Hand-written line lexers: the dispatcher and the shared line scanner (`Lx`).

mod batch;
mod continuation;
mod css;
mod csv;
mod generic;
mod ini;
mod json;
mod keywords;
mod markdown;
mod markup;
mod spec;
mod toml;
mod yaml;

use super::{Lang, Span, Tok};
use batch::lex_batch;
use css::lex_css;
use csv::lex_csv;
use generic::lex_generic;
use ini::lex_ini;
use json::lex_json;
use markdown::lex_markdown;
use markup::lex_markup;
use spec::spec_for;
use toml::lex_toml;
use yaml::lex_yaml;

/// Colours `line` (without its line ending) starting in `state`; returns the state for the
/// next line. Spans are byte ranges on char boundaries, sorted and non-overlapping.
pub fn lex_line(lang: Lang, line: &str, state: u8, out: &mut Vec<Span>) -> u8 {
    let mut lx = Lx { b: line.as_bytes(), out, i: 0 };
    match lang {
        Lang::Plain => state,
        Lang::Json => lex_json(&mut lx),
        Lang::Xml => lex_markup(&mut lx, state, false),
        Lang::Html => lex_markup(&mut lx, state, true),
        Lang::Css => lex_css(&mut lx, state),
        Lang::Yaml => lex_yaml(&mut lx, state),
        Lang::Toml => lex_toml(&mut lx, state),
        Lang::Ini => lex_ini(&mut lx),
        Lang::Markdown => lex_markdown(&mut lx, state),
        Lang::Csv => lex_csv(&mut lx, state, b','),
        Lang::Tsv => lex_csv(&mut lx, state, b'\t'),
        Lang::Batch => lex_batch(&mut lx),
        _ => lex_generic(&mut lx, spec_for(lang), state),
    }
}

struct Lx<'a, 'b> {
    b: &'a [u8],
    out: &'b mut Vec<Span>,
    i: usize,
}

impl Lx<'_, '_> {
    fn push(&mut self, start: usize, end: usize, tok: Tok) {
        if end <= start || tok == Tok::Normal {
            return;
        }
        if let Some(l) = self.out.last_mut()
            && l.tok == tok
            && l.end as usize == start
        {
            l.end = end as u32;
            return;
        }
        self.out.push(Span { start: start as u32, end: end as u32, tok });
    }
    fn at(&self, s: &str) -> bool {
        self.b[self.i..].starts_with(s.as_bytes())
    }
    fn peek(&self, k: usize) -> u8 {
        *self.b.get(self.i + k).unwrap_or(&0)
    }
    fn len(&self) -> usize {
        self.b.len()
    }
    /// Finds `pat` from `from`; returns the index after it.
    fn find_from(&self, from: usize, pat: &[u8]) -> Option<usize> {
        self.b.get(from..)?.windows(pat.len()).position(|w| w == pat).map(|p| from + p + pat.len())
    }
    fn rest(&mut self, tok: Tok) {
        let (s, e) = (self.i, self.len());
        self.push(s, e, tok);
        self.i = e;
    }
    fn ident_end(&self, from: usize) -> usize {
        let mut j = from;
        while j < self.b.len() && is_ident(self.b[j]) {
            j += 1;
        }
        j
    }
    fn number_end(&self, from: usize) -> usize {
        let b = self.b;
        let mut j = from;
        if j + 1 < b.len() && b[j] == b'0' && matches!(b[j + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O') {
            j += 2;
        }
        while j < b.len() {
            let c = b[j];
            let part = c.is_ascii_alphanumeric() || c == b'_' || (c == b'.' && j + 1 < b.len() && b[j + 1].is_ascii_digit());
            // An exponent sign (not in hex numbers).
            let sign = (c == b'+' || c == b'-') && j > from && matches!(b[j - 1], b'e' | b'E') && !b[from..j].iter().any(|c| matches!(c, b'x' | b'X'));
            if part || sign {
                j += 1;
            } else {
                break;
            }
        }
        j
    }
    /// Scans a quoted string starting after the opening quote; returns (end, closed).
    fn string_end(&self, from: usize, quote: u8, escapes: bool, doubled: bool) -> (usize, bool) {
        let b = self.b;
        let mut j = from;
        while j < b.len() {
            let c = b[j];
            if escapes && c == b'\\' {
                j += 2;
                continue;
            }
            if c == quote {
                if doubled && j + 1 < b.len() && b[j + 1] == quote {
                    j += 2;
                    continue;
                }
                return (j + 1, true);
            }
            j += 1;
        }
        (b.len(), false)
    }
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

fn is_ident_start(c: u8) -> bool {
    c.is_ascii_alphabetic() || c == b'_' || c >= 0x80
}

fn is_punct(c: u8) -> bool {
    matches!(c, b'+' | b'-' | b'*' | b'/' | b'%' | b'=' | b'<' | b'>' | b'!' | b'&' | b'|' | b'^' | b'~' | b'?' | b':')
}
