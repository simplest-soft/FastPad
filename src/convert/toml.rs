//! TOML 1.0 reader (tables, arrays of tables, dotted and quoted keys, inline tables, all
//! string kinds, hex/octal/binary and `_` separators; dates kept as strings) and writer.

use super::{Value, json, line_col, normalize_number};

struct P<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
}

pub fn parse(text: &str) -> Result<Value, String> {
    let mut p = P { s: text, b: text.as_bytes(), i: 0 };
    let mut root: Vec<(String, Value)> = Vec::new();
    // Path of the current table; `true` = the last element is in an array of tables.
    let mut current: Vec<String> = Vec::new();
    let mut in_array = false;
    // Headers of explicitly defined tables ([a.b]), to reject duplicates.
    let mut defined: Vec<Vec<String>> = Vec::new();
    loop {
        p.ws_nl();
        if p.i >= p.b.len() {
            break;
        }
        if p.b[p.i] == b'[' {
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
                // A new element of an array of tables starts with no sub-tables defined.
                defined.retain(|d| !d.starts_with(&key));
                let (last, parent) = key.split_last().unwrap();
                let t = table_at(&mut root, parent, true, &p)?;
                match t.iter_mut().find(|(k, _)| k == last) {
                    Some((_, Value::Arr(a))) => a.push(Value::Obj(Vec::new())),
                    Some(_) => return Err(p.err(&format!("'{last}' is already defined and is not an array of tables"))),
                    None => t.push((last.clone(), Value::Arr(vec![Value::Obj(Vec::new())]))),
                }
            } else {
                if defined.contains(&key) {
                    return Err(p.err(&format!("the table [{}] is defined twice", key.join("."))));
                }
                defined.push(key.clone());
                table_at(&mut root, &key, true, &p)?;
            }
            current = key;
            in_array = arr;
            continue;
        }
        let key = p.key()?;
        p.ws();
        if p.b.get(p.i) != Some(&b'=') {
            return Err(p.err("expected '='"));
        }
        p.i += 1;
        p.ws();
        let v = p.value(0)?;
        p.end_line()?;
        let _ = in_array;
        let t = table_at(&mut root, &current, true, &p)?;
        let (last, parent) = key.split_last().unwrap();
        let t = table_at(t, parent, false, &p)?;
        if t.iter().any(|(k, _)| k == last) {
            return Err(p.err(&format!("'{last}' is defined twice")));
        }
        t.push((last.clone(), v));
    }
    Ok(Value::Obj(root))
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
    fn err(&self, msg: &str) -> String {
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
            Some(b'"') => {
                if r.starts_with("\"\"\"") {
                    self.ml_basic().map(Value::Str)
                } else {
                    self.basic_string().map(Value::Str)
                }
            }
            Some(b'\'') => {
                if r.starts_with("'''") {
                    self.ml_literal().map(Value::Str)
                } else {
                    self.literal_string().map(Value::Str)
                }
            }
            Some(b'[') => {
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
            Some(b'{') => {
                self.i += 1;
                let mut o: Vec<(String, Value)> = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Value::Obj(o));
                }
                loop {
                    let key = self.key()?;
                    self.ws();
                    if self.b.get(self.i) != Some(&b'=') {
                        return Err(self.err("expected '='"));
                    }
                    self.i += 1;
                    self.ws();
                    let v = self.value(depth + 1)?;
                    let (last, parent) = key.split_last().unwrap();
                    let t = table_at(&mut o, parent, false, self)?;
                    if t.iter().any(|(k, _)| k == last) {
                        return Err(self.err(&format!("'{last}' is defined twice")));
                    }
                    t.push((last.clone(), v));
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
            _ => {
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
    }

    fn basic_string(&mut self) -> Result<String, String> {
        self.i += 1;
        let mut out = String::new();
        loop {
            let Some(&c) = self.b.get(self.i) else { return Err(self.err("unterminated string")) };
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\n' => return Err(self.err("unterminated string")),
                b'\\' => self.escape(&mut out)?,
                _ => {
                    let ch = self.s[self.i..].chars().next().unwrap();
                    out.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<(), String> {
        self.i += 1;
        let Some(&e) = self.b.get(self.i) else { return Err(self.err("unterminated string")) };
        self.i += 1;
        match e {
            b'b' => out.push('\u{8}'),
            b't' => out.push('\t'),
            b'n' => out.push('\n'),
            b'f' => out.push('\u{c}'),
            b'r' => out.push('\r'),
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'e' => out.push('\u{1b}'),
            b'u' | b'U' => {
                let len = if e == b'u' { 4 } else { 8 };
                let h = self.s.get(self.i..self.i + len).ok_or_else(|| self.err("invalid escape"))?;
                let c = u32::from_str_radix(h, 16).ok().and_then(char::from_u32).ok_or_else(|| self.err("invalid escape"))?;
                out.push(c);
                self.i += len;
            }
            _ => return Err(self.err("invalid escape")),
        }
        Ok(())
    }

    fn literal_string(&mut self) -> Result<String, String> {
        self.i += 1;
        let r = &self.s[self.i..];
        let e = r.find(['\'', '\n']).ok_or_else(|| self.err("unterminated string"))?;
        if r.as_bytes()[e] == b'\n' {
            return Err(self.err("unterminated string"));
        }
        let s = r[..e].to_string();
        self.i += e + 1;
        Ok(s)
    }

    fn skip_first_newline(&mut self) {
        if self.s[self.i..].starts_with("\r\n") {
            self.i += 2;
        } else if self.s[self.i..].starts_with('\n') {
            self.i += 1;
        }
    }

    fn ml_basic(&mut self) -> Result<String, String> {
        self.i += 3;
        self.skip_first_newline();
        let mut out = String::new();
        loop {
            let r = &self.s[self.i..];
            if r.is_empty() {
                return Err(self.err("unterminated string"));
            }
            if let Some(after) = r.strip_prefix("\"\"\"") {
                // Up to two extra quotes belong to the content.
                let extra = after.chars().take_while(|&c| c == '"').count().min(2);
                for _ in 0..extra {
                    out.push('"');
                }
                self.i += 3 + extra;
                return Ok(out.replace("\r\n", "\n"));
            }
            if let Some(rest) = r.strip_prefix('\\') {
                // Line-ending backslash trims the following whitespace.
                let after = rest.trim_start_matches([' ', '\t']);
                if after.starts_with('\n') || after.starts_with("\r\n") {
                    let skip = r.len() - r[1..].trim_start().len();
                    self.i += skip;
                    continue;
                }
                self.escape(&mut out)?;
                continue;
            }
            let ch = r.chars().next().unwrap();
            out.push(ch);
            self.i += ch.len_utf8();
        }
    }

    fn ml_literal(&mut self) -> Result<String, String> {
        self.i += 3;
        self.skip_first_newline();
        let r = &self.s[self.i..];
        let e = r.find("'''").ok_or_else(|| self.err("unterminated string"))?;
        let extra = r[e + 3..].chars().take_while(|&c| c == '\'').count().min(2);
        let s = r[..e + extra].replace("\r\n", "\n");
        self.i += e + 3 + extra;
        Ok(s)
    }
}

fn is_date(t: &str) -> bool {
    let b = t.as_bytes();
    let date = b.len() >= 10 && b[4] == b'-' && b[7] == b'-' && b[..4].iter().all(u8::is_ascii_digit);
    let time = b.len() >= 8 && b[2] == b':' && b[5] == b':' && b[..2].iter().all(u8::is_ascii_digit);
    date || time
}

// ------------------------------------------------------------------ writer

fn bare_key(k: &str) -> bool {
    !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn key_out(k: &str) -> String {
    if bare_key(k) {
        k.to_string()
    } else {
        let mut s = String::new();
        json::escape(k, &mut s);
        s
    }
}

fn str_out(s: &str) -> String {
    if s.contains('\n') && !s.contains("\"\"\"") && !s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        let body = s.replace('\\', "\\\\");
        return format!("\"\"\"\n{body}\"\"\"");
    }
    let mut out = String::new();
    json::escape(s, &mut out);
    out
}

/// Inline form of a value (arrays and inline tables).
fn inline(v: &Value, notes: &mut Vec<String>, path: &str) -> Option<String> {
    Some(match v {
        Value::Null => {
            note_null(notes, path);
            return None;
        }
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => n.clone(),
        Value::Str(s) => str_out(s),
        Value::Arr(a) => {
            let parts: Vec<String> = a.iter().enumerate().filter_map(|(i, x)| inline(x, notes, &format!("{path}[{i}]"))).collect();
            format!("[{}]", parts.join(", "))
        }
        Value::Obj(o) => {
            let parts: Vec<String> = o.iter().filter_map(|(k, x)| inline(x, notes, &format!("{path}.{k}")).map(|s| format!("{} = {s}", key_out(k)))).collect();
            if parts.is_empty() { "{}".to_string() } else { format!("{{ {} }}", parts.join(", ")) }
        }
    })
}

fn note_null(notes: &mut Vec<String>, path: &str) {
    notes.push(format!("TOML has no null: \"{}\" was left out", path.trim_start_matches('.')));
}

fn as_obj(v: &Value) -> Option<&Vec<(String, Value)>> {
    match v {
        Value::Obj(o) => Some(o),
        _ => None,
    }
}

fn is_table_array(v: &Value) -> bool {
    matches!(v, Value::Arr(a) if !a.is_empty() && a.iter().all(|x| as_obj(x).is_some()))
}

pub fn write(v: &Value, notes: &mut Vec<String>) -> String {
    let root: Vec<(String, Value)> = match v {
        Value::Obj(o) => o.clone(),
        Value::Arr(_) => {
            notes.push("TOML needs a table at the top: the list was written under \"items\"".into());
            vec![("items".into(), v.clone())]
        }
        other => {
            notes.push("TOML needs a table at the top: the value was written as \"value\"".into());
            vec![("value".into(), other.clone())]
        }
    };
    let mut out = String::new();
    table(&root, &[], &mut out, notes);
    // Remove a leading blank line.
    out.trim_start_matches('\n').to_string()
}

fn table(o: &[(String, Value)], path: &[String], out: &mut String, notes: &mut Vec<String>) {
    let dotted = |k: &str| -> String { path.iter().map(|p| key_out(p)).chain(std::iter::once(key_out(k))).collect::<Vec<_>>().join(".") };
    let pstr = path.join(".");
    // Plain keys first.
    for (k, x) in o {
        let sub = matches!(x, Value::Obj(_)) || is_table_array(x);
        if sub {
            continue;
        }
        if let Some(s) = inline(x, notes, &format!("{pstr}.{k}")) {
            out.push_str(&format!("{} = {s}\n", key_out(k)));
        }
    }
    for (k, x) in o {
        let mut p = path.to_vec();
        p.push(k.clone());
        match x {
            Value::Obj(c) => {
                let has_plain = c.iter().any(|(_, y)| !(matches!(y, Value::Obj(_)) || is_table_array(y)));
                if has_plain || c.is_empty() {
                    out.push_str(&format!("\n[{}]\n", dotted(k)));
                }
                table(c, &p, out, notes);
            }
            Value::Arr(a) if is_table_array(x) => {
                for c in a.iter().filter_map(as_obj) {
                    out.push_str(&format!("\n[[{}]]\n", dotted(k)));
                    table(c, &p, out, notes);
                }
            }
            _ => {}
        }
    }
}
