//! JSON re-indenting and minifying, token by token (comments and key order kept).

/// Re-indents JSON token by token, keeping comments, number spellings and key order.
/// Trailing commas are removed. With an empty indent, produces compact JSON (comments dropped).
pub fn json_format(text: &str, indent: &str) -> Result<String, String> {
    crate::convert::json::parse(text)?;
    let toks = json_tokens(text);
    let mut w = Writer { out: String::with_capacity(text.len()), indent, minify: indent.is_empty(), depth: 0, pending: false, prev_open: false };
    for (k, t) in toks.iter().enumerate() {
        let opened = matches!(t, JT::Open(_));
        match *t {
            JT::Open(c) => w.open(c),
            JT::Close(c) => w.close(c),
            JT::Comma => {
                // A trailing comma (before a closing bracket or the end) is dropped.
                let next = toks[k + 1..].iter().find(|t| !matches!(t, JT::Comment(..)));
                if !matches!(next, Some(JT::Close(_)) | None) {
                    w.out.push(',');
                }
                w.pending = true;
            }
            JT::Colon => w.out.push_str(if w.minify { ":" } else { ": " }),
            JT::Scalar(s) => w.scalar(s),
            JT::Comment(..) if w.minify => continue,
            JT::Comment(s, same_line, line) => w.comment(s, same_line, line),
        }
        w.prev_open = opened;
    }
    if !w.minify {
        w.out.push('\n');
    }
    Ok(w.out)
}

/// Formatted output; `pending` means the next value or bracket starts a new line.
struct Writer<'a> {
    out: String,
    indent: &'a str,
    minify: bool,
    depth: usize,
    pending: bool,
    /// The last token was an opening bracket (empty collections stay on one line).
    prev_open: bool,
}

impl Writer<'_> {
    fn new_line(&mut self) {
        if !self.minify {
            self.out.push('\n');
            for _ in 0..self.depth {
                self.out.push_str(self.indent);
            }
        }
    }

    fn open(&mut self, c: u8) {
        if self.pending {
            self.new_line();
        }
        self.out.push(c as char);
        self.depth += 1;
        self.pending = true;
    }

    fn close(&mut self, c: u8) {
        self.depth = self.depth.saturating_sub(1);
        if !self.prev_open {
            self.new_line();
        }
        self.out.push(c as char);
        self.pending = false;
    }

    fn scalar(&mut self, s: &str) {
        if self.pending {
            self.new_line();
        }
        self.out.push_str(s);
        self.pending = false;
    }

    /// A comment stays on the line of the previous token when it was there.
    fn comment(&mut self, s: &str, same_line: bool, line: bool) {
        if same_line && !self.out.is_empty() {
            self.out.push(' ');
        } else if !self.out.is_empty() {
            self.new_line();
        }
        self.out.push_str(s.trim_end());
        if line || !same_line {
            self.pending = true;
        }
    }
}

enum JT<'a> {
    Open(u8),
    Close(u8),
    Comma,
    Colon,
    Scalar(&'a str),
    /// Text, on the same line as the previous token, is a line comment.
    Comment(&'a str, bool, bool),
}

fn json_tokens(text: &str) -> Vec<JT<'_>> {
    let b = text.as_bytes();
    let mut v = Vec::new();
    let mut i = 0;
    let mut newline_since = true;
    while i < b.len() {
        let c = b[i];
        let (tok, end) = match c {
            b'\n' | b' ' | b'\t' | b'\r' => {
                newline_since |= c == b'\n';
                i += 1;
                continue;
            }
            b'/' if matches!(b.get(i + 1), Some(b'/') | Some(b'*')) => {
                let line = b[i + 1] == b'/';
                let end = comment_end(text, i, line);
                (JT::Comment(&text[i..end], !newline_since, line), end)
            }
            b'{' | b'[' => (JT::Open(c), i + 1),
            b'}' | b']' => (JT::Close(c), i + 1),
            b',' => (JT::Comma, i + 1),
            b':' => (JT::Colon, i + 1),
            b'"' => {
                let end = string_end(b, i);
                (JT::Scalar(&text[i..end]), end)
            }
            _ => {
                let end = b[i..].iter().position(|c| matches!(c, b',' | b']' | b'}' | b':' | b' ' | b'\t' | b'\r' | b'\n' | b'/')).map_or(b.len(), |p| i + p);
                (JT::Scalar(&text[i..end]), end)
            }
        };
        v.push(tok);
        newline_since = false;
        i = end;
    }
    v
}

/// The end of a `//` comment (before the line break) or a `/* */` comment.
fn comment_end(text: &str, i: usize, line: bool) -> usize {
    if line { text[i..].find('\n').map(|e| i + e).unwrap_or(text.len()) } else { text[i + 2..].find("*/").map(|e| i + e + 4).unwrap_or(text.len()) }
}

/// The end of the string starting at `i` (after its closing quote).
fn string_end(b: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    while j < b.len() && b[j] != b'"' {
        if b[j] == b'\\' {
            j += 1;
        }
        j += 1;
    }
    (j + 1).min(b.len())
}
