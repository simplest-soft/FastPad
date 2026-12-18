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
