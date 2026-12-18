//! YAML flow collections: [a, b] and {k: v}.

use super::read::MAX_DEPTH;
use super::scalar::{key_string, plain_scalar, scalar_text};
use crate::convert::Value;
use std::collections::HashMap;

/// Flow collections: [a, b], {k: v}.
/// Parses a whole flow collection (`text` holds nothing else but spaces).
pub(super) fn parse_flow(text: &str, anchors: &HashMap<String, Value>) -> Result<Value, String> {
    let mut fp = Flow { s: text.as_bytes(), t: text, i: 0, anchors, depth: 0 };
    let v = fp.value()?;
    fp.ws();
    if fp.i < text.len() {
        return Err("unexpected text after a flow collection".into());
    }
    Ok(v)
}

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
            Some(b'[') => self.list(),
            Some(b'{') => self.mapping(),
            Some(b'"') | Some(b'\'') => self.quoted(),
            Some(b'*') => self.alias(),
            _ => Ok(self.plain()),
        };
        self.depth -= 1;
        r
    }

    /// Before an item: true (and consumed) at the closing bracket.
    fn at_close(&mut self, close: u8, unterminated: &str) -> Result<bool, String> {
        self.ws();
        match self.s.get(self.i) {
            Some(&c) if c == close => {
                self.i += 1;
                Ok(true)
            }
            None => Err(unterminated.into()),
            _ => Ok(false),
        }
    }

    /// After an item: `,` goes on, the closing bracket ends the collection (true).
    fn after_item(&mut self, close: u8, expected: &str) -> Result<bool, String> {
        match self.s.get(self.i) {
            Some(b',') => {
                self.i += 1;
                Ok(false)
            }
            Some(&c) if c == close => {
                self.i += 1;
                Ok(true)
            }
            _ => Err(expected.into()),
        }
    }

    /// `[a, b]`; a `key: value` item is a single-pair mapping (`[a: 1]`).
    fn list(&mut self) -> Result<Value, String> {
        self.i += 1;
        let mut v = Vec::new();
        while !self.at_close(b']', "unterminated flow list")? {
            let item = self.value()?;
            self.ws();
            if self.s.get(self.i) == Some(&b':') {
                self.i += 1;
                let val = self.value()?;
                v.push(Value::Obj(vec![(key_string(item), val)]));
                self.ws();
            } else {
                v.push(item);
            }
            if self.after_item(b']', "expected ',' or ']' in a flow list")? {
                break;
            }
        }
        Ok(Value::Arr(v))
    }

    /// `{k: v}`; a key without a value is null.
    fn mapping(&mut self) -> Result<Value, String> {
        self.i += 1;
        let mut items = Vec::new();
        while !self.at_close(b'}', "unterminated flow mapping")? {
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
            if self.after_item(b'}', "expected ',' or '}' in a flow mapping")? {
                break;
            }
        }
        Ok(Value::Obj(items))
    }

    /// A double-quoted (backslash escapes) or single-quoted (`''` for a quote) string.
    fn quoted(&mut self) -> Result<Value, String> {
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

    /// `*name`: the value of an anchor defined earlier.
    fn alias(&mut self) -> Result<Value, String> {
        let st = self.i + 1;
        while self.i < self.s.len() && !matches!(self.s[self.i], b',' | b']' | b'}' | b' ') {
            self.i += 1;
        }
        let name = &self.t[st..self.i];
        self.anchors.get(name).cloned().ok_or_else(|| format!("unknown alias *{name}"))
    }

    /// A plain scalar up to a flow indicator or a `:` followed by a blank or indicator.
    fn plain(&mut self) -> Value {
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
        plain_scalar(&self.t[st..self.i])
    }
}
