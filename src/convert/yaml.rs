//! YAML 1.2 (core schema) reader for the common subset (block and flow collections, all scalar
//! styles, block scalars, anchors and aliases, several documents), and a block-style writer.

use super::{Value, normalize_number};
use std::collections::HashMap;

struct P {
    lines: Vec<String>,
    pos: usize,
    anchors: HashMap<String, Value>,
    depth: usize,
}

const MAX_DEPTH: usize = 256;

pub fn parse(text: &str) -> Result<Value, String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut docs: Vec<Vec<String>> = vec![Vec::new()];
    let mut explicit = false;
    // The newline that ends the last line does not start another (empty) line.
    for l in text.strip_suffix('\n').unwrap_or(&text).split('\n') {
        if l == "---" || l.starts_with("--- ") || l.starts_with("---\t") {
            if !docs.last().unwrap().iter().all(|x| is_blank(x)) || explicit {
                docs.push(Vec::new());
            }
            explicit = true;
            let rest = l[3..].trim();
            if !rest.is_empty() {
                docs.last_mut().unwrap().push(rest.to_string());
            }
            continue;
        }
        if l == "..." {
            docs.push(Vec::new());
            explicit = false;
            continue;
        }
        if l.starts_with('%') && docs.last().unwrap().iter().all(|x| is_blank(x)) {
            continue; // directive
        }
        docs.last_mut().unwrap().push(l.to_string());
    }
    // Drop empty trailing/leading documents created by markers.
    let docs: Vec<Vec<String>> = docs.into_iter().filter(|d| !d.iter().all(|x| is_blank(x))).collect();
    let mut values = Vec::new();
    for lines in docs {
        let mut p = P { lines, pos: 0, anchors: HashMap::new(), depth: 0 };
        let v = p.node(0)?;
        if let Some((n, _, _)) = p.peek() {
            return Err(format!("unexpected indentation (line {})", n + 1));
        }
        values.push(v);
    }
    Ok(match values.len() {
        0 => Value::Null,
        1 => values.pop().unwrap(),
        _ => Value::Arr(values),
    })
}

fn is_blank(l: &str) -> bool {
    let t = l.trim();
    t.is_empty() || t.starts_with('#')
}

fn indent_of(l: &str) -> usize {
    l.len() - l.trim_start_matches(' ').len()
}

/// Removes a trailing comment (" #...") outside quotes.
fn strip_comment(s: &str) -> &str {
    let b = s.as_bytes();
    let mut q: Option<u8> = None;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match q {
            Some(b'"') => {
                if c == b'\\' {
                    i += 1;
                } else if c == b'"' {
                    q = None;
                }
            }
            Some(_) => {
                if c == b'\'' {
                    q = None;
                }
            }
            None => {
                let at_token = i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'[' | b'{' | b',');
                if (c == b'"' || c == b'\'') && at_token {
                    q = Some(c);
                } else if c == b'#' && (i == 0 || b[i - 1] == b' ' || b[i - 1] == b'\t') {
                    return s[..i].trim_end();
                }
            }
        }
        i += 1;
    }
    s.trim_end()
}

/// Finds the ':' separating a mapping key, outside quotes and brackets.
fn key_split(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    if b.first() == Some(&b'"') || b.first() == Some(&b'\'') {
        let q = b[0];
        i = 1;
        while i < b.len() {
            if q == b'"' && b[i] == b'\\' {
                i += 2;
                continue;
            }
            if b[i] == q {
                if q == b'\'' && b.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                break;
            }
            i += 1;
        }
        i += 1;
        let rest = &s[i.min(s.len())..];
        let t = rest.trim_start();
        if t.starts_with(':') && (t.len() == 1 || t.as_bytes()[1] == b' ' || t.as_bytes()[1] == b'\t') {
            return Some(s.len() - t.len());
        }
        return None;
    }
    if matches!(b.first(), Some(b'[') | Some(b'{') | Some(b'&') | Some(b'*') | Some(b'!') | Some(b'|') | Some(b'>')) && !(b.first() == Some(&b'&') || b.first() == Some(&b'!')) {
        return None;
    }
    while i < b.len() {
        if b[i] == b':' && (i + 1 == b.len() || b[i + 1] == b' ' || b[i + 1] == b'\t') {
            return Some(i);
        }
        i += 1;
    }
    None
}

impl P {
    fn err(&self, line: usize, msg: &str) -> String {
        format!("{msg} (line {})", line + 1)
    }

    /// Next non-blank line: (index, indent, content without comment).
    fn peek(&mut self) -> Option<(usize, usize, String)> {
        while self.pos < self.lines.len() {
            let l = &self.lines[self.pos];
            if is_blank(l) {
                self.pos += 1;
                continue;
            }
            let ind = indent_of(l);
            return Some((self.pos, ind, strip_comment(&l[ind..]).to_string()));
        }
        None
    }

    fn node(&mut self, min_indent: usize) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("nesting is too deep".into());
        }
        let r = self.node_inner(min_indent);
        self.depth -= 1;
        r
    }

    fn node_inner(&mut self, min_indent: usize) -> Result<Value, String> {
        let Some((n, ind, c)) = self.peek() else { return Ok(Value::Null) };
        if ind < min_indent {
            return Ok(Value::Null);
        }
        if c == "-" || c.starts_with("- ") || c.starts_with("-\t") {
            return self.seq(ind);
        }
        // Anchor or tag alone on a line before a nested block.
        if (c.starts_with('&') || c.starts_with('!')) && !c.contains(' ') && key_split(&c).is_none() {
            self.pos += 1;
            let v = self.node(min_indent)?;
            if let Some(a) = c.strip_prefix('&') {
                self.anchors.insert(a.to_string(), v.clone());
            }
            return Ok(v);
        }
        if key_split(&c).is_some() {
            return self.map(ind);
        }
        if c.starts_with("? ") {
            return Err(self.err(n, "complex keys ('? ') are not supported"));
        }
        self.pos += 1;
        if c.starts_with('|') || c.starts_with('>') {
            // A block scalar on its own line (for example a whole document).
            return Ok(Value::Str(self.block_scalar(&c, ind.saturating_sub(1), n)?));
        }
        self.inline_value(&c, ind.saturating_sub(1), n)
    }

    fn seq(&mut self, ind: usize) -> Result<Value, String> {
        let mut items = Vec::new();
        while let Some((n, i, c)) = self.peek() {
            if i != ind || !(c == "-" || c.starts_with("- ") || c.starts_with("-\t")) {
                if i > ind {
                    return Err(self.err(n, "bad indentation of a list item"));
                }
                break;
            }
            let rest = c[1..].trim_start();
            if rest.is_empty() {
                self.pos += 1;
                items.push(self.node(ind + 1)?);
            } else if rest.starts_with('|') || rest.starts_with('>') {
                // `- |`: a block scalar item, indented relative to the dash.
                self.pos += 1;
                items.push(Value::Str(self.block_scalar(rest, ind, n)?));
            } else {
                // Re-indent the rest as its own line and parse it as a nested node.
                let off = 1 + (c[1..].len() - c[1..].trim_start().len());
                let raw = self.lines[n].clone();
                let raw_rest = &raw[ind + off..];
                self.lines[n] = format!("{}{}", " ".repeat(ind + off), raw_rest);
                items.push(self.node(ind + 1)?);
            }
        }
        Ok(Value::Arr(items))
    }

    fn map(&mut self, ind: usize) -> Result<Value, String> {
        let mut items = Vec::new();
        while let Some((n, i, c)) = self.peek() {
            if i < ind {
                break;
            }
            if i > ind {
                return Err(self.err(n, "bad indentation of a mapping entry"));
            }
            if c.starts_with("- ") || c == "-" {
                break;
            }
            let Some(k) = key_split(&c) else { return Err(self.err(n, "expected 'key: value'")) };
            let key = scalar_text(c[..k].trim(), n)?;
            let rest = c[k + 1..].trim().to_string();
            self.pos += 1;
            let v = self.value_after(&rest, ind, n)?;
            Value::obj_insert(&mut items, key, v);
        }
        Ok(Value::Obj(items))
    }

    /// The value following "key:" (or an anchor/tag).
    fn value_after(&mut self, rest: &str, ind: usize, n: usize) -> Result<Value, String> {
        let mut rest = rest.trim();
        let mut anchor = None;
        let mut force_str = false;
        loop {
            if let Some(a) = rest.strip_prefix('&') {
                let e = a.find([' ', '\t']).unwrap_or(a.len());
                anchor = Some(a[..e].to_string());
                rest = a[e..].trim_start();
            } else if let Some(t) = rest.strip_prefix('!') {
                let e = t.find([' ', '\t']).unwrap_or(t.len());
                force_str = &t[..e] == "!str";
                rest = t[e..].trim_start();
            } else {
                break;
            }
        }
        let v = if rest.is_empty() {
            match self.peek() {
                Some((_, i, _)) if i > ind => self.node(ind + 1)?,
                Some((_, i, c)) if i == ind && (c.starts_with("- ") || c == "-") => self.seq(ind)?,
                _ => Value::Null,
            }
        } else if rest.starts_with('|') || rest.starts_with('>') {
            Value::Str(self.block_scalar(rest, ind, n)?)
        } else {
            self.inline_value(rest, ind, n)?
        };
        // `!!str` keeps scalars as text.
        let v = if force_str {
            match v {
                Value::Num(s) => Value::Str(s),
                Value::Bool(b) => Value::Str(b.to_string()),
                Value::Null => Value::Str(String::new()),
                v => v,
            }
        } else {
            v
        };
        if let Some(a) = anchor {
            self.anchors.insert(a, v.clone());
        }
        Ok(v)
    }

    /// A value written on the current line, possibly continued on more-indented lines.
    fn inline_value(&mut self, first: &str, ind: usize, n: usize) -> Result<Value, String> {
        let mut text = first.to_string();
        if let Some(a) = text.strip_prefix('*') {
            let name = a.trim();
            return self.anchors.get(name).cloned().ok_or_else(|| self.err(n, &format!("unknown alias *{name}")));
        }
        if text.starts_with('&') || text.starts_with('!') {
            return self.value_after(&text, ind, n);
        }
        let flow = text.starts_with('[') || text.starts_with('{');
        let quoted = text.starts_with('"') || text.starts_with('\'');
        // Continuation lines.
        loop {
            let complete = if flow {
                flow_balanced(&text)
            } else if quoted {
                quote_closed(&text)
            } else {
                false
            };
            if complete {
                break;
            }
            match self.peek() {
                Some((_, i, _)) if i > ind => {
                    let raw = self.lines[self.pos].clone();
                    let t = if quoted { raw.trim().to_string() } else { strip_comment(raw.trim()).to_string() };
                    self.pos += 1;
                    text.push(' ');
                    text.push_str(&t);
                }
                _ => break,
            }
        }
        if flow {
            let mut fp = Flow { s: text.as_bytes(), t: &text, i: 0, anchors: &self.anchors, depth: 0 };
            let v = fp.value().map_err(|e| self.err(n, &e))?;
            fp.ws();
            if fp.i < text.len() {
                return Err(self.err(n, "unexpected text after a flow collection"));
            }
            return Ok(v);
        }
        if quoted {
            return Ok(Value::Str(scalar_text(&text, n)?));
        }
        Ok(plain_scalar(&text))
    }

    fn block_scalar(&mut self, header: &str, ind: usize, n: usize) -> Result<String, String> {
        let literal = header.starts_with('|');
        let mut chomp = 'c';
        let mut explicit: Option<usize> = None;
        for c in header[1..].chars() {
            match c {
                '-' => chomp = 's',
                '+' => chomp = 'k',
                '1'..='9' => explicit = Some(c as usize - '0' as usize),
                ' ' | '\t' => break,
                _ => return Err(self.err(n, "invalid block scalar header")),
            }
        }
        // Collect raw lines (blank lines included) that belong to the scalar.
        let mut raw: Vec<String> = Vec::new();
        let mut content_ind = explicit.map(|e| ind + e);
        while self.pos < self.lines.len() {
            let l = &self.lines[self.pos];
            if l.trim().is_empty() {
                raw.push(String::new());
                self.pos += 1;
                continue;
            }
            let li = indent_of(l);
            let ci = *content_ind.get_or_insert(li);
            if li < ci || li <= ind {
                break;
            }
            raw.push(l[ci..].to_string());
            self.pos += 1;
        }
        // Trailing blank lines belong to chomping.
        let mut trailing = 0;
        while raw.last().is_some_and(|l| l.is_empty()) {
            raw.pop();
            trailing += 1;
        }
        let mut s = String::new();
        if literal {
            s = raw.join("\n");
        } else {
            let mut prev_more = false;
            for (i, l) in raw.iter().enumerate() {
                let more = l.starts_with(' ') || l.starts_with('\t');
                if i > 0 {
                    if l.is_empty() || raw[i - 1].is_empty() || more || prev_more {
                        s.push('\n');
                    } else {
                        s.push(' ');
                    }
                }
                prev_more = more;
                s.push_str(l);
            }
            // Folded: an empty line produced one '\n' above per blank; normalize "\n\n" pairs.
            s = fold_blank_lines(&s);
        }
        if !raw.is_empty() {
            match chomp {
                's' => {}
                'k' => {
                    s.push('\n');
                    for _ in 0..trailing {
                        s.push('\n');
                    }
                }
                _ => s.push('\n'),
            }
        } else if chomp == 'k' {
            for _ in 0..trailing {
                s.push('\n');
            }
        }
        Ok(s)
    }
}

fn fold_blank_lines(s: &str) -> String {
    // In folded scalars, "a\n\nb" (from a blank line) means one line break between a and b.
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' && chars.peek() == Some(&'\n') {
            chars.next();
            out.push('\n');
            while chars.peek() == Some(&'\n') {
                chars.next();
                out.push('\n');
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn flow_balanced(s: &str) -> bool {
    let mut depth = 0i32;
    let mut q: Option<char> = None;
    let mut esc = false;
    for c in s.chars() {
        if let Some(qc) = q {
            if esc {
                esc = false;
            } else if qc == '"' && c == '\\' {
                esc = true;
            } else if c == qc {
                q = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => q = Some(c),
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    depth <= 0 && q.is_none()
}

fn quote_closed(s: &str) -> bool {
    let b = s.as_bytes();
    let q = b[0];
    let mut i = 1;
    while i < b.len() {
        if q == b'"' && b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i] == q {
            if q == b'\'' && b.get(i + 1) == Some(&b'\'') {
                i += 2;
                continue;
            }
            return true;
        }
        i += 1;
    }
    false
}

/// Decodes a quoted or plain scalar to text.
fn scalar_text(s: &str, n: usize) -> Result<String, String> {
    let s = s.trim();
    if let Some(body) = s.strip_prefix('\'') {
        let Some(body) = body.strip_suffix('\'') else { return Err(format!("unterminated quoted string (line {})", n + 1)) };
        return Ok(fold_quoted(&body.replace("''", "'")));
    }
    if let Some(body) = s.strip_prefix('"') {
        let Some(body) = body.strip_suffix('"') else { return Err(format!("unterminated quoted string (line {})", n + 1)) };
        let mut out = String::new();
        let mut it = body.chars().peekable();
        while let Some(c) = it.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('0') => out.push('\0'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some(' ') => out.push(' '),
                Some('e') => out.push('\u{1b}'),
                Some('N') => out.push('\u{85}'),
                Some('_') => out.push('\u{a0}'),
                Some(k @ ('x' | 'u' | 'U')) => {
                    let len = match k {
                        'x' => 2,
                        'u' => 4,
                        _ => 8,
                    };
                    let h: String = it.by_ref().take(len).collect();
                    let c = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32).ok_or_else(|| format!("invalid escape (line {})", n + 1))?;
                    out.push(c);
                }
                _ => return Err(format!("invalid escape (line {})", n + 1)),
            }
        }
        return Ok(out);
    }
    Ok(s.to_string())
}

fn fold_quoted(s: &str) -> String {
    s.to_string()
}

/// Resolves a plain scalar with the YAML 1.2 core schema.
pub fn plain_scalar(s: &str) -> Value {
    let s = s.trim();
    match s {
        "" | "~" | "null" | "Null" | "NULL" => return Value::Null,
        "true" | "True" | "TRUE" => return Value::Bool(true),
        "false" | "False" | "FALSE" => return Value::Bool(false),
        _ => {}
    }
    let lower = s.to_ascii_lowercase();
    let numeric_shape = s.bytes().next().is_some_and(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.')) && !lower.contains("inf") && !lower.contains("nan");
    if numeric_shape && let Some(n) = normalize_number(s) {
        return Value::Num(n);
    }
    Value::Str(s.to_string())
}

/// Flow collections: [a, b], {k: v}.
struct Flow<'a> {
    s: &'a [u8],
    t: &'a str,
    i: usize,
    anchors: &'a HashMap<String, Value>,
    depth: usize,
}

impl Flow<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n') {
            self.i += 1;
        }
    }

    fn value(&mut self) -> Result<Value, String> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("nesting is too deep".into());
        }
        self.ws();
        let r = match self.s.get(self.i) {
            Some(b'[') => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b']') => {
                            self.i += 1;
                            break;
                        }
                        None => return Err("unterminated flow list".into()),
                        _ => {}
                    }
                    let item = self.value()?;
                    self.ws();
                    // Single-pair mapping inside a list: [a: 1]
                    if self.s.get(self.i) == Some(&b':') {
                        self.i += 1;
                        let val = self.value()?;
                        let k = key_string(item);
                        v.push(Value::Obj(vec![(k, val)]));
                        self.ws();
                    } else {
                        v.push(item);
                    }
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err("expected ',' or ']' in a flow list".into()),
                    }
                }
                Ok(Value::Arr(v))
            }
            Some(b'{') => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b'}') => {
                            self.i += 1;
                            break;
                        }
                        None => return Err("unterminated flow mapping".into()),
                        _ => {}
                    }
                    let k = key_string(self.value()?);
                    self.ws();
                    let val = if self.s.get(self.i) == Some(&b':') {
                        self.i += 1;
                        self.ws();
                        if matches!(self.s.get(self.i), Some(b',') | Some(b'}')) { Value::Null } else { self.value()? }
                    } else {
                        Value::Null
                    };
                    Value::obj_insert(&mut items, k, val);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            break;
                        }
                        _ => return Err("expected ',' or '}' in a flow mapping".into()),
                    }
                }
                Ok(Value::Obj(items))
            }
            Some(b'"') | Some(b'\'') => {
                let q = self.s[self.i];
                let st = self.i;
                self.i += 1;
                while self.i < self.s.len() {
                    if q == b'"' && self.s[self.i] == b'\\' {
                        self.i += 2;
                        continue;
                    }
                    if self.s[self.i] == q {
                        if q == b'\'' && self.s.get(self.i + 1) == Some(&b'\'') {
                            self.i += 2;
                            continue;
                        }
                        break;
                    }
                    self.i += 1;
                }
                if self.i >= self.s.len() {
                    return Err("unterminated quoted string".into());
                }
                self.i += 1;
                Ok(Value::Str(scalar_text(&self.t[st..self.i], 0)?))
            }
            Some(b'*') => {
                let st = self.i + 1;
                while self.i < self.s.len() && !matches!(self.s[self.i], b',' | b']' | b'}' | b' ') {
                    self.i += 1;
                }
                let name = &self.t[st..self.i];
                self.anchors.get(name).cloned().ok_or_else(|| format!("unknown alias *{name}"))
            }
            _ => {
                let st = self.i;
                while self.i < self.s.len() {
                    let c = self.s[self.i];
                    if matches!(c, b',' | b']' | b'}' | b'[' | b'{') {
                        break;
                    }
                    if c == b':' && matches!(self.s.get(self.i + 1), None | Some(b' ') | Some(b',') | Some(b']') | Some(b'}')) {
                        break;
                    }
                    self.i += 1;
                }
                Ok(plain_scalar(&self.t[st..self.i]))
            }
        };
        self.depth -= 1;
        r
    }
}

fn key_string(v: Value) -> String {
    match v {
        Value::Str(s) | Value::Num(s) => s,
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        other => super::json::write(&other, ""),
    }
}

// ------------------------------------------------------------------ writer

/// Whether a string must be quoted to stay a string (also for YAML 1.1 readers).
pub fn needs_quotes(s: &str) -> bool {
    if s.is_empty() || s.trim() != s {
        return true;
    }
    if !matches!(plain_scalar(s), Value::Str(_)) {
        return true;
    }
    let l = s.to_ascii_lowercase();
    if matches!(l.as_str(), "yes" | "no" | "on" | "off" | "y" | "n" | ".inf" | "-.inf" | "+.inf" | ".nan") {
        return true;
    }
    let first = s.chars().next().unwrap();
    // Number-like text ("007", "1:30", "0x1F", "1_000") is a number in YAML 1.1 readers.
    if (first.is_ascii_digit() || "+-.".contains(first)) && s.chars().all(|c| c.is_ascii_hexdigit() || "+-._:xXoO".contains(c)) {
        return true;
    }
    if "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        // "-x" is fine as plain only if not followed by a space; keep it simple: quote.
        return true;
    }
    if s.contains(": ") || s.contains(" #") || s.ends_with(':') || s.contains('\t') {
        return true;
    }
    s.chars().any(|c| c.is_control() || c == '\u{FEFF}')
}

fn quoted(s: &str) -> String {
    let mut out = String::new();
    super::json::escape(s, &mut out);
    out
}

/// One-line form of a value: scalars, and collections in flow (JSON) form. The writers only
/// pass scalars and empty collections here.
fn scalar_out(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => n.clone(),
        Value::Str(s) => {
            if needs_quotes(s) {
                quoted(s)
            } else {
                s.clone()
            }
        }
        Value::Arr(_) | Value::Obj(_) => super::json::write(v, "").trim_end().to_string(),
    }
}

/// A multi-line string that can be written as a literal block.
fn as_block(s: &str) -> Option<&'static str> {
    if !s.contains('\n') || s.contains('\r') || s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return None;
    }
    if s.starts_with(' ') || s.starts_with('\n') || s.ends_with("\n\n") {
        return None;
    }
    Some(if s.ends_with('\n') { "|" } else { "|-" })
}

pub fn write(v: &Value, _notes: &mut Vec<String>) -> String {
    let mut out = String::new();
    match v {
        Value::Arr(a) if !a.is_empty() => write_seq(a, 0, &mut out),
        Value::Obj(o) if !o.is_empty() => write_map(o, 0, &mut out),
        Value::Str(s) if as_block(s).is_some() => {
            out.push_str(as_block(s).unwrap());
            out.push('\n');
            write_block_lines(s, 2, &mut out);
        }
        _ => {
            out.push_str(&scalar_out(v));
            out.push('\n');
        }
    }
    out
}

fn write_block_lines(s: &str, ind: usize, out: &mut String) {
    for l in s.strip_suffix('\n').unwrap_or(s).split('\n') {
        if !l.is_empty() {
            out.push_str(&" ".repeat(ind));
            out.push_str(l);
        }
        out.push('\n');
    }
}

fn key_out(k: &str) -> String {
    if needs_quotes(k) || k.contains('\n') { quoted(k) } else { k.to_string() }
}

fn write_map(o: &[(String, Value)], ind: usize, out: &mut String) {
    let pad = " ".repeat(ind);
    for (k, v) in o {
        out.push_str(&pad);
        out.push_str(&key_out(k));
        out.push(':');
        match v {
            Value::Str(s) if as_block(s).is_some() => {
                out.push(' ');
                out.push_str(as_block(s).unwrap());
                out.push('\n');
                write_block_lines(s, ind + 2, out);
            }
            Value::Obj(c) if !c.is_empty() => {
                out.push('\n');
                write_map(c, ind + 2, out);
            }
            Value::Arr(a) if !a.is_empty() => {
                out.push('\n');
                write_seq(a, ind + 2, out);
            }
            _ => {
                out.push(' ');
                out.push_str(&scalar_out(v));
                out.push('\n');
            }
        }
    }
}

fn write_seq(a: &[Value], ind: usize, out: &mut String) {
    let pad = " ".repeat(ind);
    for v in a {
        match v {
            Value::Obj(o) if !o.is_empty() => {
                let mut tmp = String::new();
                write_map(o, ind + 2, &mut tmp);
                out.push_str(&pad);
                out.push_str("- ");
                out.push_str(&tmp[ind + 2..]);
            }
            Value::Arr(c) if !c.is_empty() => {
                let mut tmp = String::new();
                write_seq(c, ind + 2, &mut tmp);
                out.push_str(&pad);
                out.push_str("- ");
                out.push_str(&tmp[ind + 2..]);
            }
            Value::Str(s) if as_block(s).is_some() => {
                out.push_str(&pad);
                out.push_str("- ");
                out.push_str(as_block(s).unwrap());
                out.push('\n');
                write_block_lines(s, ind + 2, out);
            }
            _ => {
                out.push_str(&pad);
                out.push_str("- ");
                out.push_str(&scalar_out(v));
                out.push('\n');
            }
        }
    }
}
