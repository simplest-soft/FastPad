//! XML and HTML re-indenting and minifying.

#[derive(Debug, PartialEq)]
enum XTok<'a> {
    Open(&'a str, &'a str),  // name, full tag text
    Close(&'a str, &'a str), // name, full text
    SelfClose(&'a str),
    Text(&'a str),
    Other(&'a str), // comment, PI, doctype, CDATA
}

const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
const RAW: &[&str] = &["script", "style", "pre", "textarea"];

fn xml_tokens(text: &str, html: bool) -> Result<Vec<XTok<'_>>, String> {
    let mut v = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let r = &text[i..];
        if !r.starts_with('<') {
            let e = r.find('<').unwrap_or(r.len());
            v.push(XTok::Text(&r[..e]));
            i += e;
            continue;
        }
        let other_end = other_markup_end(r);
        let e = match other_end {
            Some(end_pat) => r.find(end_pat).map(|e| e + end_pat.len()),
            None => tag_end(r),
        };
        let Some(e) = e else {
            let (l, c) = crate::convert::line_col(text, i);
            return Err(format!("unterminated tag (line {l}, column {c})"));
        };
        if other_end.is_some() {
            v.push(XTok::Other(&r[..e]));
            i += e;
        } else {
            i = push_tag(&mut v, text, i, e, html);
        }
    }
    Ok(v)
}

/// The end of a comment, CDATA section, processing instruction or declaration at the start of
/// `r`; None for an element tag.
fn other_markup_end(r: &str) -> Option<&'static str> {
    if r.starts_with("<!--") {
        Some("-->")
    } else if r.starts_with("<![CDATA[") {
        Some("]]>")
    } else if r.starts_with("<?") {
        Some("?>")
    } else if r.starts_with("<!") {
        Some(">")
    } else {
        None
    }
}

/// The end of the tag at the start of `r`: after a '>' outside attribute quotes.
fn tag_end(r: &str) -> Option<usize> {
    let mut q: Option<u8> = None;
    r.bytes().enumerate().find_map(|(k, c)| {
        match q {
            Some(qc) if c == qc => q = None,
            Some(_) => {}
            None if c == b'"' || c == b'\'' => q = Some(c),
            None if c == b'>' => return Some(k + 1),
            None => {}
        }
        None
    })
}

/// Pushes the tag `text[i..i + len]`; returns where scanning goes on (after the raw content
/// of an HTML `script`, `style`, `pre` or `textarea` element, kept as one token).
fn push_tag<'a>(v: &mut Vec<XTok<'a>>, text: &'a str, i: usize, len: usize, html: bool) -> usize {
    let tag = &text[i..i + len];
    if let Some(n) = tag.strip_prefix("</") {
        v.push(XTok::Close(n.trim_end_matches('>').trim(), tag));
        return i + len;
    }
    let name_end = tag[1..].find(|c: char| c.is_whitespace() || c == '>' || c == '/').map(|k| k + 1).unwrap_or(tag.len());
    let name = &tag[1..name_end];
    let lower = name.to_ascii_lowercase();
    if tag.ends_with("/>") || (html && VOID.contains(&lower.as_str())) {
        v.push(XTok::SelfClose(tag));
        return i + len;
    }
    v.push(XTok::Open(name, tag));
    let after = i + len;
    if !(html && RAW.contains(&lower.as_str())) {
        return after;
    }
    let close = format!("</{lower}");
    let content_len = text[after..].to_ascii_lowercase().find(&close).unwrap_or(text.len() - after);
    v.push(XTok::Other(&text[after..after + content_len]));
    after + content_len
}

pub fn xml_format(text: &str, indent: &str, html: bool) -> Result<String, String> {
    if !html {
        crate::convert::xml::parse(text).map_err(|e| format!("XML error: {e}"))?;
    }
    let toks = xml_tokens(text, html)?;
    let mut f = Formatter { out: String::new(), indent, depth: 0 };
    let mut k = 0;
    while k < toks.len() {
        match &toks[k] {
            XTok::Open(..) => {
                k += f.open(&toks[k..]);
                continue;
            }
            XTok::Close(_, tag) => {
                f.depth = f.depth.saturating_sub(1);
                f.line(tag);
            }
            XTok::SelfClose(tag) => f.line(tag),
            XTok::Other(t) => {
                let in_raw = matches!(toks.get(k.wrapping_sub(1)), Some(XTok::Open(n, _)) if html && RAW.contains(&n.to_ascii_lowercase().as_str()));
                if in_raw {
                    f.raw_content(t);
                } else {
                    f.line(t.trim());
                }
            }
            XTok::Text(t) => t.lines().map(str::trim).filter(|l| !l.is_empty()).for_each(|l| f.line(l)),
        }
        k += 1;
    }
    Ok(f.out)
}

/// Indented output, one tag or text line per line.
struct Formatter<'a> {
    out: String,
    indent: &'a str,
    depth: usize,
}

impl Formatter<'_> {
    fn line(&mut self, text: &str) {
        self.out.push_str(&format!("{}{text}\n", self.indent.repeat(self.depth)));
    }

    /// The opening tag starting `toks`: `<a>text</a>` and `<a></a>` stay on one line,
    /// otherwise the content is indented. Returns the tokens used.
    fn open(&mut self, toks: &[XTok]) -> usize {
        let XTok::Open(name, tag) = &toks[0] else { return 1 };
        if let (Some(XTok::Text(t)), Some(XTok::Close(cn, ct))) = (toks.get(1), toks.get(2))
            && cn == name
            && !t.contains('\n')
        {
            self.line(&format!("{tag}{}{ct}", t.trim()));
            return 3;
        }
        if let Some(XTok::Close(cn, ct)) = toks.get(1)
            && cn == name
        {
            self.line(&format!("{tag}{ct}"));
            return 2;
        }
        self.line(tag);
        self.depth += 1;
        1
    }

    /// Raw element content, kept verbatim (without its surrounding line breaks).
    fn raw_content(&mut self, t: &str) {
        let trimmed = t.trim_matches(['\r', '\n']);
        if !trimmed.trim().is_empty() {
            self.out.push_str(trimmed);
            self.out.push('\n');
        }
    }
}

pub fn xml_minify(text: &str, html: bool) -> Result<String, String> {
    if !html {
        crate::convert::xml::parse(text).map_err(|e| format!("XML error: {e}"))?;
    }
    let toks = xml_tokens(text, html)?;
    let mut out = String::new();
    for t in &toks {
        match t {
            XTok::Open(_, s) | XTok::Close(_, s) | XTok::SelfClose(s) => out.push_str(s),
            XTok::Other(s) => {
                if !s.starts_with("<!--") {
                    out.push_str(s);
                }
            }
            XTok::Text(s) => {
                if !s.trim().is_empty() {
                    // Collapse whitespace runs.
                    let mut prev_ws = false;
                    for c in s.chars() {
                        if c.is_whitespace() {
                            if !prev_ws {
                                out.push(' ');
                            }
                            prev_ws = true;
                        } else {
                            out.push(c);
                            prev_ws = false;
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}
