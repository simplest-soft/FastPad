//! CSV / TSV reader (delimiter detection, quoted fields with delimiters, quotes and line
//! breaks) and writer (union of keys as columns, nested objects as `parent.child`).

use super::{Value, is_json_number};

/// Detects the delimiter from the first line: `,` `;` tab or `|`.
pub fn detect_delimiter(text: &str) -> char {
    let first = text.lines().next().unwrap_or("");
    let mut best = (',', 0);
    for d in [',', ';', '\t', '|'] {
        let mut n = 0;
        let mut q = false;
        for c in first.chars() {
            if c == '"' {
                q = !q;
            } else if c == d && !q {
                n += 1;
            }
        }
        if n > best.1 {
            best = (d, n);
        }
    }
    best.0
}

/// Splits into records of fields.
pub fn records(text: &str, d: char) -> Result<Vec<Vec<String>>, String> {
    let mut r = Records { rows: Vec::new(), row: Vec::new(), field: String::new(), line: 1, any: false };
    let mut it = text.chars().peekable();
    let mut quote_line = None;
    while let Some(c) = it.next() {
        if quote_line.is_some() {
            if r.quoted_char(c, &mut it) {
                quote_line = None;
            }
            continue;
        }
        match c {
            '"' if r.field.is_empty() => {
                quote_line = Some(r.line);
                r.any = true;
            }
            c if c == d => {
                r.row.push(std::mem::take(&mut r.field));
                r.any = true;
            }
            '\r' | '\n' => {
                if c == '\r' && it.peek() == Some(&'\n') {
                    it.next();
                }
                r.line += 1;
                r.end_record();
            }
            _ => {
                r.field.push(c);
                r.any = true;
            }
        }
    }
    if let Some(l) = quote_line {
        return Err(format!("unterminated quoted field (starts on line {l})"));
    }
    r.end_record();
    Ok(r.rows)
}

/// Records read so far, and the record and field being read (`any`: it has content).
struct Records {
    rows: Vec<Vec<String>>,
    row: Vec<String>,
    field: String,
    line: usize,
    any: bool,
}

impl Records {
    /// A character inside a quoted field (`""` is a quote); true at its closing quote.
    fn quoted_char(&mut self, c: char, it: &mut std::iter::Peekable<std::str::Chars>) -> bool {
        if c == '"' {
            if it.peek() != Some(&'"') {
                return true;
            }
            it.next();
            self.field.push('"');
        } else {
            if c == '\n' {
                self.line += 1;
            }
            self.field.push(c);
        }
        false
    }

    /// Ends the record, unless it is an empty line.
    fn end_record(&mut self) {
        if self.any || !self.field.is_empty() {
            self.row.push(std::mem::take(&mut self.field));
            self.rows.push(std::mem::take(&mut self.row));
        }
        self.any = false;
    }
}

/// Infers numbers and booleans with strict JSON syntax (so "007" stays text).
pub fn infer(s: &str) -> Value {
    match s {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ if is_json_number(s) => Value::Num(s.to_string()),
        _ => Value::Str(s.to_string()),
    }
}

/// Reads a table: the first row is the header; returns a list of records.
pub fn parse(text: &str, delim: Option<char>) -> Result<Value, String> {
    let d = delim.unwrap_or_else(|| detect_delimiter(text));
    let rows = records(text, d)?;
    let Some((header, body)) = rows.split_first() else { return Ok(Value::Arr(Vec::new())) };
    let mut names: Vec<String> = Vec::new();
    for (i, h) in header.iter().enumerate() {
        let mut n = if h.trim().is_empty() { format!("column{}", i + 1) } else { h.clone() };
        let base = n.clone();
        let mut k = 2;
        while names.contains(&n) {
            n = format!("{base}_{k}");
            k += 1;
        }
        names.push(n);
    }
    let mut out = Vec::new();
    for r in body {
        let mut obj = Vec::new();
        for (i, f) in r.iter().enumerate() {
            let key = names.get(i).cloned().unwrap_or_else(|| format!("column{}", i + 1));
            obj.push((key, infer(f)));
        }
        for n in names.iter().skip(r.len()) {
            obj.push((n.clone(), Value::Str(String::new())));
        }
        out.push(Value::Obj(obj));
    }
    Ok(Value::Arr(out))
}

fn flatten(prefix: &str, v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::Obj(o) if !o.is_empty() => {
            for (k, x) in o {
                let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                flatten(&key, x, out);
            }
        }
        Value::Arr(_) | Value::Obj(_) => out.push((prefix.to_string(), super::json::write(v, ""))),
        Value::Null => out.push((prefix.to_string(), String::new())),
        Value::Bool(b) => out.push((prefix.to_string(), b.to_string())),
        Value::Num(n) => out.push((prefix.to_string(), n.clone())),
        Value::Str(s) => out.push((prefix.to_string(), s.clone())),
    }
}

fn field(s: &str, d: char) -> String {
    if s.contains(d) || s.contains('"') || s.contains('\n') || s.contains('\r') || s.starts_with(' ') || s.ends_with(' ') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn write(v: &Value, d: char, notes: &mut Vec<String>) -> String {
    // Rows: a list of records; a single object becomes one row; a list of scalars one column.
    let rows: Vec<Value> = match v {
        Value::Arr(a) => a.clone(),
        Value::Obj(o) => {
            // An object holding exactly one list of records (e.g. {"items": [...]}) is a table.
            if o.len() == 1
                && let Value::Arr(a) = &o[0].1
                && a.iter().all(|x| matches!(x, Value::Obj(_)))
            {
                notes.push(format!("wrote the list \"{}\" as the table", o[0].0));
                a.clone()
            } else {
                vec![v.clone()]
            }
        }
        _ => vec![v.clone()],
    };
    let mut flat: Vec<Vec<(String, String)>> = Vec::new();
    let mut cols: Vec<String> = Vec::new();
    for r in &rows {
        let mut f = Vec::new();
        match r {
            Value::Obj(_) => flatten("", r, &mut f),
            other => flatten("value", other, &mut f),
        }
        for (k, _) in &f {
            if !cols.contains(k) {
                cols.push(k.clone());
            }
        }
        flat.push(f);
    }
    if rows.iter().any(|r| matches!(r, Value::Obj(o) if o.iter().any(|(_, x)| matches!(x, Value::Arr(a) if !a.is_empty())))) {
        notes.push("lists inside records were written as JSON text".into());
    }
    let mut out = String::new();
    out.push_str(&cols.iter().map(|c| field(c, d)).collect::<Vec<_>>().join(&d.to_string()));
    out.push('\n');
    for f in flat {
        let line: Vec<String> = cols.iter().map(|c| f.iter().find(|(k, _)| k == c).map(|(_, v)| field(v, d)).unwrap_or_default()).collect();
        out.push_str(&line.join(&d.to_string()));
        out.push('\n');
    }
    out
}
