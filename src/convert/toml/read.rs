//! TOML reader: tables, keys and values.

use super::P;
use crate::convert::{Value, line_col, normalize_number};

pub fn parse(text: &str) -> Result<Value, String> {
    let mut p = P { s: text, b: text.as_bytes(), i: 0 };
    let mut doc = Doc { root: Vec::new(), current: Vec::new(), defined: Vec::new() };
    loop {
        p.ws_nl();
        if p.i >= p.b.len() {
            break;
        }
        if p.b[p.i] == b'[' {
            doc.table_header(&mut p)?;
        } else {
            doc.key_value(&mut p)?;
        }
    }
    Ok(Value::Obj(doc.root))
}

/// The document being read.
struct Doc {
    root: Vec<(String, Value)>,
    /// Path of the current table.
    current: Vec<String>,
    /// Headers of explicitly defined tables ([a.b]), to reject duplicates.
    defined: Vec<Vec<String>>,
}

impl Doc {
    /// `[table]` or `[[array of tables]]`: the table that following keys go into.
    fn table_header(&mut self, p: &mut P) -> Result<(), String> {
        let arr = p.b.get(p.i + 1) == Some(&b'[');
        p.i += if arr { 2 } else { 1 };
        p.ws();
        let key = p.key()?;
        p.ws();
        let close = if arr { "]]" } else { "]" };
        if !p.s[p.i..].starts_with(close) {
            return Err(p.err(&format!("expected '{close}'")));
        }
        p.i += close.len();
        p.end_line()?;
        if arr {
            self.push_array_table(&key, p)?;
        } else {
            if self.defined.contains(&key) {
                return Err(p.err(&format!("the table [{}] is defined twice", key.join("."))));
            }
            self.defined.push(key.clone());
            table_at(&mut self.root, &key, true, p)?;
        }
        self.current = key;
        Ok(())
    }

    /// A new element of an array of tables, which starts with no sub-tables defined.
    fn push_array_table(&mut self, key: &[String], p: &P) -> Result<(), String> {
        self.defined.retain(|d| !d.starts_with(key));
        let (last, parent) = key.split_last().unwrap();
        let t = table_at(&mut self.root, parent, true, p)?;
        match t.iter_mut().find(|(k, _)| k == last) {
            Some((_, Value::Arr(a))) => a.push(Value::Obj(Vec::new())),
            Some(_) => return Err(p.err(&format!("'{last}' is already defined and is not an array of tables"))),
            None => t.push((last.clone(), Value::Arr(vec![Value::Obj(Vec::new())]))),
        }
        Ok(())
    }

    /// `key = value` in the current table; dotted keys make nested tables.
    fn key_value(&mut self, p: &mut P) -> Result<(), String> {
        let key = p.key()?;
        p.ws();
        if p.b.get(p.i) != Some(&b'=') {
            return Err(p.err("expected '='"));
        }
        p.i += 1;
        p.ws();
        let v = p.value(0)?;
        p.end_line()?;
        let t = table_at(&mut self.root, &self.current, true, p)?;
        let (last, parent) = key.split_last().unwrap();
        let t = table_at(t, parent, false, p)?;
        if t.iter().any(|(k, _)| k == last) {
            return Err(p.err(&format!("'{last}' is defined twice")));
        }
        t.push((last.clone(), v));
        Ok(())
    }
}

/// The table at `path` (creating tables as needed); the last element of an array of tables
/// is followed.
fn table_at<'a>(mut t: &'a mut Vec<(String, Value)>, path: &[String], follow_arrays: bool, p: &P) -> Result<&'a mut Vec<(String, Value)>, String> {
    for k in path {
        let idx = match t.iter().position(|(n, _)| n == k) {
            Some(i) => i,
            None => {
                t.push((k.clone(), Value::Obj(Vec::new())));
                t.len() - 1
            }
        };
        t = match &mut t[idx].1 {
            Value::Obj(o) => o,
            // The last table of an array of tables.
            Value::Arr(a) if follow_arrays => match a.last_mut() {
                Some(Value::Obj(o)) => o,
                _ => return Err(p.err(&format!("'{k}' is not a table"))),
            },
            _ => return Err(p.err(&format!("'{k}' is not a table"))),
        };
    }
    Ok(t)
}

impl P<'_> {
    pub(super) fn err(&self, msg: &str) -> String {
        let (l, c) = line_col(self.s, self.i);
        format!("{msg} (line {l}, column {c})")
    }

    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t') {
            self.i += 1;
        }
    }

    fn comment(&mut self) {
        if self.b.get(self.i) == Some(&b'#') {
            while self.i < self.b.len() && self.b[self.i] != b'\n' {
                self.i += 1;
            }
        }
    }

    fn ws_nl(&mut self) {
        loop {
            self.ws();
            self.comment();
            match self.b.get(self.i) {
                Some(b'\n') | Some(b'\r') => self.i += 1,
                _ => return,
            }
        }
    }

    fn end_line(&mut self) -> Result<(), String> {
        self.ws();
        self.comment();
        match self.b.get(self.i) {
            None | Some(b'\n') => Ok(()),
            Some(b'\r') if self.b.get(self.i + 1) == Some(&b'\n') => Ok(()),
            _ => Err(self.err("expected the end of the line")),
        }
    }

    fn key(&mut self) -> Result<Vec<String>, String> {
        let mut parts = Vec::new();
        loop {
            self.ws();
            let part = match self.b.get(self.i) {
                Some(b'"') => self.basic_string()?,
                Some(b'\'') => self.literal_string()?,
                _ => {
                    let st = self.i;
                    while self.i < self.b.len() && (self.b[self.i].is_ascii_alphanumeric() || matches!(self.b[self.i], b'_' | b'-')) {
                        self.i += 1;
                    }
                    if st == self.i {
                        return Err(self.err("expected a key"));
                    }
                    self.s[st..self.i].to_string()
                }
            };
            parts.push(part);
            self.ws();
            if self.b.get(self.i) == Some(&b'.') {
                self.i += 1;
            } else {
                return Ok(parts);
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, String> {
        if depth > 256 {
            return Err(self.err("nesting is too deep"));
        }
        let r = &self.s[self.i..];
        match self.b.get(self.i) {
            None => Err(self.err("expected a value")),
            Some(b'"') if r.starts_with("\"\"\"") => self.ml_basic().map(Value::Str),
            Some(b'"') => self.basic_string().map(Value::Str),
            Some(b'\'') if r.starts_with("'''") => self.ml_literal().map(Value::Str),
            Some(b'\'') => self.literal_string().map(Value::Str),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.inline_table(depth),
            _ => self.bare_value(),
        }
    }

    /// `[a, b]`, over several lines if needed (a trailing comma is allowed).
    fn array(&mut self, depth: usize) -> Result<Value, String> {
        self.i += 1;
        let mut a = Vec::new();
        loop {
            self.ws_nl();
            if self.b.get(self.i) == Some(&b']') {
                self.i += 1;
                break;
            }
            a.push(self.value(depth + 1)?);
            self.ws_nl();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    break;
                }
                _ => return Err(self.err("expected ',' or ']'")),
            }
        }
        Ok(Value::Arr(a))
    }

    /// `{ a = 1, b.c = 2 }` on one line; dotted keys make nested tables.
    fn inline_table(&mut self, depth: usize) -> Result<Value, String> {
        self.i += 1;
        let mut o: Vec<(String, Value)> = Vec::new();
        self.ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(Value::Obj(o));
        }
        loop {
            self.inline_entry(&mut o, depth)?;
            self.ws();
            match self.b.get(self.i) {
                Some(b',') => {
                    self.i += 1;
                    self.ws();
                }
                Some(b'}') => {
                    self.i += 1;
                    break;
                }
                _ => return Err(self.err("expected ',' or '}'")),
            }
        }
        Ok(Value::Obj(o))
    }

    /// One `key = value` of an inline table.
    fn inline_entry(&mut self, o: &mut Vec<(String, Value)>, depth: usize) -> Result<(), String> {
        let key = self.key()?;
        self.ws();
        if self.b.get(self.i) != Some(&b'=') {
            return Err(self.err("expected '='"));
        }
        self.i += 1;
        self.ws();
        let v = self.value(depth + 1)?;
        let (last, parent) = key.split_last().unwrap();
        let t = table_at(o, parent, false, self)?;
        if t.iter().any(|(k, _)| k == last) {
            return Err(self.err(&format!("'{last}' is defined twice")));
        }
        t.push((last.clone(), v));
        Ok(())
    }

    /// A boolean, special float, date/time (kept as text) or number.
    fn bare_value(&mut self) -> Result<Value, String> {
        let st = self.i;
        while self.i < self.b.len() && !matches!(self.b[self.i], b',' | b']' | b'}' | b'\n' | b'\r' | b'#') {
            self.i += 1;
        }
        // Dates may contain one space ("1979-05-27 07:32:00").
        let t = self.s[st..self.i].trim_end();
        self.i = st + t.len();
        match t {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            "inf" | "+inf" | "-inf" | "nan" | "+nan" | "-nan" => Ok(Value::Str(t.to_string())),
            _ if is_date(t) => Ok(Value::Str(t.to_string())),
            _ => match normalize_number(t) {
                Some(n) => Ok(Value::Num(n)),
                None => {
                    self.i = st;
                    Err(self.err(&format!("invalid value '{t}'")))
                }
            },
        }
    }
}

fn is_date(t: &str) -> bool {
    let b = t.as_bytes();
    let date = b.len() >= 10 && b[4] == b'-' && b[7] == b'-' && b[..4].iter().all(u8::is_ascii_digit);
    let time = b.len() >= 8 && b[2] == b':' && b[5] == b':' && b[..2].iter().all(u8::is_ascii_digit);
    date || time
}
