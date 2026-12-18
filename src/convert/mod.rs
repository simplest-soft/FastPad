//! Conversion between JSON, YAML, XML, CSV, TSV and TOML through one order-preserving tree.
//! Numbers keep their original text; writers report what they could not represent exactly.

pub mod csv;
pub mod json;
pub mod toml;
pub mod xml;
pub mod yaml;

use crate::syntax::Lang;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// JSON-valid number text.
    Num(String),
    Str(String),
    Arr(Vec<Value>),
    Obj(Vec<(String, Value)>),
}

impl Value {
    /// Inserts into an object; a duplicate key replaces the earlier value (in place).
    pub fn obj_insert(items: &mut Vec<(String, Value)>, k: String, v: Value) {
        if let Some(e) = items.iter_mut().find(|(ek, _)| *ek == k) {
            e.1 = v;
        } else {
            items.push((k, v));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataFormat {
    Json,
    Yaml,
    Xml,
    Csv,
    Tsv,
    Toml,
}

impl DataFormat {
    pub fn name(self) -> &'static str {
        match self {
            DataFormat::Json => "JSON",
            DataFormat::Yaml => "YAML",
            DataFormat::Xml => "XML",
            DataFormat::Csv => "CSV",
            DataFormat::Tsv => "TSV",
            DataFormat::Toml => "TOML",
        }
    }

    pub fn lang(self) -> Lang {
        match self {
            DataFormat::Json => Lang::Json,
            DataFormat::Yaml => Lang::Yaml,
            DataFormat::Xml => Lang::Xml,
            DataFormat::Csv => Lang::Csv,
            DataFormat::Tsv => Lang::Tsv,
            DataFormat::Toml => Lang::Toml,
        }
    }

    pub fn from_lang(l: Lang) -> Option<DataFormat> {
        Some(match l {
            Lang::Json => DataFormat::Json,
            Lang::Yaml => DataFormat::Yaml,
            Lang::Xml | Lang::Html => DataFormat::Xml,
            Lang::Csv => DataFormat::Csv,
            Lang::Tsv => DataFormat::Tsv,
            Lang::Toml => DataFormat::Toml,
            _ => return None,
        })
    }
}

/// The source format: from the document's language, else sniffed from the text.
pub fn detect_source(lang: Lang, text: &str) -> Option<DataFormat> {
    if let Some(f) = DataFormat::from_lang(lang) {
        return Some(f);
    }
    let t = text.trim_start_matches('\u{FEFF}').trim_start();
    if t.starts_with('{') || t.starts_with('[') {
        if json::parse(t).is_ok() {
            return Some(DataFormat::Json);
        }
        if t.starts_with('[') && toml::parse(t).is_ok() {
            return Some(DataFormat::Toml);
        }
    }
    if t.starts_with('<') {
        return Some(DataFormat::Xml);
    }
    if t.starts_with("---") {
        return Some(DataFormat::Yaml);
    }
    let first = t.lines().next().unwrap_or("");
    if first.contains('\t') {
        return Some(DataFormat::Tsv);
    }
    if first.contains(" = ") && toml::parse(t).is_ok() {
        return Some(DataFormat::Toml);
    }
    if first.contains(": ") || first.ends_with(':') || first.starts_with("- ") {
        return Some(DataFormat::Yaml);
    }
    if first.contains(',') || first.contains(';') {
        return Some(DataFormat::Csv);
    }
    None
}

pub fn parse(text: &str, from: DataFormat) -> Result<Value, String> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    match from {
        DataFormat::Json => json::parse(text),
        DataFormat::Yaml => yaml::parse(text),
        DataFormat::Xml => xml::parse(text),
        DataFormat::Csv => csv::parse(text, None),
        DataFormat::Tsv => csv::parse(text, Some('\t')),
        DataFormat::Toml => toml::parse(text),
    }
}

/// Writes `v` in `to`; returns the text (LF line endings) and notes.
pub fn write(v: &Value, to: DataFormat, indent: &str) -> (String, Vec<String>) {
    let mut notes = Vec::new();
    let s = match to {
        DataFormat::Json => json::write(v, indent),
        DataFormat::Yaml => yaml::write(v, &mut notes),
        DataFormat::Xml => xml::write(v, indent, &mut notes),
        DataFormat::Csv => csv::write(v, ',', &mut notes),
        DataFormat::Tsv => csv::write(v, '\t', &mut notes),
        DataFormat::Toml => toml::write(v, &mut notes),
    };
    (s, notes)
}

pub fn convert(text: &str, from: DataFormat, to: DataFormat, indent: &str) -> Result<(String, Vec<String>), String> {
    let v = parse(text, from).map_err(|e| format!("{} error: {e}", from.name()))?;
    Ok(write(&v, to, indent))
}

/// Line and column (1-based) of byte offset `pos`.
pub fn line_col(text: &str, pos: usize) -> (usize, usize) {
    let pos = pos.min(text.len());
    let before = &text[..pos];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map(|s| s.chars().count()).unwrap_or(0) + 1;
    (line, col)
}

/// Strict JSON number syntax check.
pub fn is_json_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && b[i] == b'-' {
        i += 1;
    }
    if i >= b.len() {
        return false;
    }
    // The integer part: 0, or digits without a leading zero.
    if b[i] == b'0' {
        i += 1;
    } else if b[i].is_ascii_digit() {
        i = digits_end(b, i);
    } else {
        return false;
    }
    if i < b.len() && b[i] == b'.' {
        let Some(e) = some_digits_end(b, i + 1) else { return false };
        i = e;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let Some(e) = some_digits_end(b, i) else { return false };
        i = e;
    }
    i == b.len()
}

fn digits_end(b: &[u8], from: usize) -> usize {
    b[from..].iter().position(|c| !c.is_ascii_digit()).map_or(b.len(), |p| from + p)
}

/// The end of at least one digit from `from`.
fn some_digits_end(b: &[u8], from: usize) -> Option<usize> {
    let e = digits_end(b, from);
    (e > from).then_some(e)
}

/// Decimal text of digits in `radix`, of any length (converted digit by digit). None when
/// empty or a digit is invalid.
fn radix_to_decimal(digits_in: &str, radix: u32) -> Option<String> {
    if digits_in.is_empty() {
        return None;
    }
    let mut digits: Vec<u8> = vec![0];
    for c in digits_in.chars() {
        let mut carry = c.to_digit(radix)?;
        for x in digits.iter_mut().rev() {
            let n = *x as u32 * radix + carry;
            *x = (n % 10) as u8;
            carry = n / 10;
        }
        while carry > 0 {
            digits.insert(0, (carry % 10) as u8);
            carry /= 10;
        }
    }
    let s: String = digits.iter().map(|d| (b'0' + d) as char).collect();
    let s = s.trim_start_matches('0');
    Some(if s.is_empty() { "0" } else { s }.to_string())
}

/// Normalizes YAML/TOML number spellings (`+1`, `0x1F`, `1_000`, `.5`, `5.`) to JSON number
/// text. Returns None when the text is not a finite number.
pub fn normalize_number(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    let (neg, body) = match t.as_bytes()[0] {
        b'-' => (true, &t[1..]),
        b'+' => (false, &t[1..]),
        _ => (false, t),
    };
    if body.starts_with('_') || body.ends_with('_') || body.contains("__") {
        return None;
    }
    let body = body.replace('_', "");
    let sign = if neg { "-" } else { "" };
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(d) = body.strip_prefix(prefix) {
            let s = radix_to_decimal(d, radix)?;
            return Some(format!("{}{s}", if s == "0" { "" } else { sign }));
        }
    }
    let mut b = body.clone();
    if b.starts_with('.') {
        b.insert(0, '0');
    }
    if let Some(i) = b.find('.')
        && (i + 1 == b.len() || !b.as_bytes()[i + 1].is_ascii_digit())
    {
        b.insert(i + 1, '0');
    }
    // Leading zeros ("007") are not numbers.
    let cand = format!("{sign}{b}");
    if is_json_number(&cand) { Some(cand) } else { None }
}
