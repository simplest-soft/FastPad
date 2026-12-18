//! Find and replace: plain, case-sensitive, whole-word and regex search (multi-line,
//! CRLF-aware), replacement templates with `$1`, `\1`, `${name}`, `\n` and `\t`.

use regex::{Captures, Regex, RegexBuilder};
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    pub query: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// A compiled search.
#[derive(Clone, Debug)]
pub struct Searcher {
    re: Regex,
    pub opts: SearchOptions,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Searcher {
    pub fn new(opts: &SearchOptions) -> Result<Searcher, String> {
        if opts.query.is_empty() {
            return Err("Enter text to find.".into());
        }
        let mut pat = if opts.regex { opts.query.clone() } else { regex::escape(&opts.query) };
        if opts.whole_word {
            let first = opts.query.chars().next().unwrap();
            let last = opts.query.chars().last().unwrap();
            if opts.regex || is_word(first) {
                pat = format!(r"\b(?:{pat})");
            }
            if opts.regex || is_word(last) {
                pat = format!(r"(?:{pat})\b");
            }
        }
        let re = RegexBuilder::new(&pat).case_insensitive(!opts.case_sensitive).multi_line(true).crlf(true).size_limit(64 << 20).build().map_err(|e| friendly_regex_error(&e))?;
        Ok(Searcher { re, opts: opts.clone() })
    }

    pub fn regex(&self) -> &Regex {
        &self.re
    }

    /// All non-empty-or-empty matches as byte ranges (empty matches are kept for regexes like `^`).
    pub fn find_all(&self, text: &str) -> Vec<Range<usize>> {
        self.re.find_iter(text).map(|m| m.range()).collect()
    }

    /// Up to `limit` matches.
    pub fn find_all_limited(&self, text: &str, limit: usize) -> Vec<Range<usize>> {
        self.re.find_iter(text).take(limit).map(|m| m.range()).collect()
    }

    /// First match at or after byte `from` (wrapping around when `wrap`).
    pub fn find_next(&self, text: &str, from: usize, wrap: bool) -> Option<Range<usize>> {
        let from = floor_char_boundary(text, from.min(text.len()));
        if let Some(m) = self.re.find_at(text, from) {
            return Some(m.range());
        }
        if wrap { self.re.find(text).map(|m| m.range()).filter(|r| r.start < from || from == 0) } else { None }
    }

    /// Last match that ends at or before byte `before` (wrapping around when `wrap`).
    pub fn find_prev(&self, text: &str, before: usize, wrap: bool) -> Option<Range<usize>> {
        let mut best: Option<Range<usize>> = None;
        let mut last: Option<Range<usize>> = None;
        for m in self.re.find_iter(text) {
            if m.end() <= before && m.start() < before {
                best = Some(m.range());
            }
            last = Some(m.range());
        }
        if best.is_some() {
            return best;
        }
        if wrap { last } else { None }
    }

    /// Replacement text for the match `range` of `text`.
    pub fn replacement(&self, text: &str, range: Range<usize>, template: &str) -> String {
        if !self.opts.regex {
            return unescape_plain(template);
        }
        match self.re.captures_at(text, range.start) {
            Some(caps) if caps.get(0).map(|m| m.range()) == Some(range.clone()) => expand(&caps, template),
            _ => unescape_plain(template),
        }
    }

    /// Replaces every match in `text`; returns (byte range, replacement) pairs.
    pub fn replace_all(&self, text: &str, template: &str) -> Vec<(Range<usize>, String)> {
        if !self.opts.regex {
            let r = unescape_plain(template);
            return self.re.find_iter(text).map(|m| (m.range(), r.clone())).collect();
        }
        self.re.captures_iter(text).map(|c| (c.get(0).unwrap().range(), expand(&c, template))).collect()
    }
}

fn floor_char_boundary(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// In plain mode only `\n`, `\t` and `\\` are special in the replacement.
fn unescape_plain(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.peek() {
                Some('n') => {
                    it.next();
                    out.push('\n');
                }
                Some('t') => {
                    it.next();
                    out.push('\t');
                }
                Some('r') => {
                    it.next();
                    out.push('\r');
                }
                Some('\\') => {
                    it.next();
                    out.push('\\');
                }
                _ => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Expands `$1`, `${1}`, `${name}`, `$$`, `\1`..`\9`, `\n`, `\t`, `\r`, `\\`.
pub fn expand(caps: &Captures, t: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = t.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let piece = match chars[i] {
            '$' => dollar_piece(&chars, i),
            '\\' => backslash_piece(&chars, i),
            _ => None,
        };
        match piece {
            Some((Piece::Text(s), next)) => {
                out.push_str(s);
                i = next;
            }
            Some((Piece::Chars(cs), next)) => {
                out.extend(cs);
                i = next;
            }
            Some((Piece::Group(name), next)) => {
                let m = match name.parse::<usize>() {
                    Ok(n) => caps.get(n),
                    Err(_) => caps.name(&name),
                };
                if let Some(m) = m {
                    out.push_str(m.as_str());
                }
                i = next;
            }
            None => {
                out.push(chars[i]);
                i += 1;
            }
        }
    }
    out
}

/// A part of a replacement template.
enum Piece<'a> {
    Text(&'static str),
    Chars(&'a [char]),
    /// A capture group by number or name.
    Group(String),
}

/// `$$`, `${name}` or `$1` / `$12` at `i`, and the index after it.
fn dollar_piece(chars: &[char], i: usize) -> Option<(Piece<'_>, usize)> {
    let n = *chars.get(i + 1)?;
    if n == '$' {
        return Some((Piece::Text("$"), i + 2));
    }
    if n == '{'
        && let Some(end) = chars[i + 2..].iter().position(|&c| c == '}')
    {
        return Some((Piece::Group(chars[i + 2..i + 2 + end].iter().collect()), i + 3 + end));
    }
    if !n.is_ascii_digit() {
        return None;
    }
    let mut j = i + 1;
    while j < chars.len() && chars[j].is_ascii_digit() && j - i <= 2 {
        j += 1;
    }
    Some((Piece::Group(chars[i + 1..j].iter().collect()), j))
}

/// A backslash escape at `i` (an unknown one is kept as written), and the index after it.
fn backslash_piece(chars: &[char], i: usize) -> Option<(Piece<'_>, usize)> {
    let piece = match *chars.get(i + 1)? {
        'n' => Piece::Text("\n"),
        't' => Piece::Text("\t"),
        'r' => Piece::Text("\r"),
        '\\' => Piece::Text("\\"),
        '$' => Piece::Text("$"),
        n @ '0'..='9' => Piece::Group(n.to_string()),
        _ => Piece::Chars(&chars[i..i + 2]),
    };
    Some((piece, i + 2))
}

/// Turns a regex compile error into one readable line.
pub fn friendly_regex_error(e: &regex::Error) -> String {
    if let regex::Error::CompiledTooBig(_) = e {
        return "The regular expression is too large.".into();
    }
    // Syntax errors: the last "error: ..." line of the report, or its last line.
    let s = e.to_string();
    let msg = s.lines().rev().find(|l| l.trim_start().starts_with("error:")).map(|l| l.trim_start()["error:".len()..].trim().to_string());
    let msg = msg.unwrap_or(s.trim().to_string());
    let m: String = msg.chars().take(1).flat_map(char::to_uppercase).chain(msg.chars().skip(1)).collect();
    format!("Invalid regular expression: {m}.")
}
