//! TOML strings: basic, literal and multi-line, with escapes.

use super::P;

impl P<'_> {
    pub(super) fn basic_string(&mut self) -> Result<String, String> {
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

    pub(super) fn literal_string(&mut self) -> Result<String, String> {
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

    pub(super) fn ml_basic(&mut self) -> Result<String, String> {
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

    pub(super) fn ml_literal(&mut self) -> Result<String, String> {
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
