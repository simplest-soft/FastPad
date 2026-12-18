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
        let (end_pat, is_other) = if r.starts_with("<!--") {
            ("-->", true)
        } else if r.starts_with("<![CDATA[") {
            ("]]>", true)
        } else if r.starts_with("<?") {
            ("?>", true)
        } else if r.starts_with("<!") {
            (">", true)
        } else {
            (">", false)
        };
        let e = if is_other {
            r.find(end_pat).map(|e| e + end_pat.len())
        } else {
            // '>' outside attribute quotes.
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
        };
        let Some(e) = e else {
            let (l, c) = crate::convert::line_col(text, i);
            return Err(format!("unterminated tag (line {l}, column {c})"));
        };
        let tag = &r[..e];
        if is_other {
            v.push(XTok::Other(tag));
        } else if let Some(n) = tag.strip_prefix("</") {
            let name = n.trim_end_matches('>').trim();
            v.push(XTok::Close(name, tag));
        } else {
            let name_end = tag[1..].find(|c: char| c.is_whitespace() || c == '>' || c == '/').map(|k| k + 1).unwrap_or(tag.len());
            let name = &tag[1..name_end];
            if tag.ends_with("/>") || (html && VOID.contains(&name.to_ascii_lowercase().as_str())) {
                v.push(XTok::SelfClose(tag));
            } else {
                v.push(XTok::Open(name, tag));
                if html && RAW.contains(&name.to_ascii_lowercase().as_str()) {
                    // Raw content up to the matching close tag.
                    let after = i + e;
                    let close = format!("</{name}");
                    let lower = text[after..].to_ascii_lowercase();
                    let ce = lower.find(&close.to_ascii_lowercase()).unwrap_or(text.len() - after);
                    v.push(XTok::Other(&text[after..after + ce]));
                    i = after + ce;
                    continue;
                }
            }
        }
        i += e;
    }
    Ok(v)
}

pub fn xml_format(text: &str, indent: &str, html: bool) -> Result<String, String> {
    if !html {
        crate::convert::xml::parse(text).map_err(|e| format!("XML error: {e}"))?;
    }
    let toks = xml_tokens(text, html)?;
    let mut out = String::new();
    let mut depth = 0usize;
    let pad = |d: usize| indent.repeat(d);
    let mut k = 0;
    while k < toks.len() {
        match &toks[k] {
            XTok::Open(name, tag) => {
                // <a>text</a> stays on one line.
                if let (Some(XTok::Text(t)), Some(XTok::Close(cn, ct))) = (toks.get(k + 1), toks.get(k + 2))
                    && cn == name
                    && !t.contains('\n')
                {
                    out.push_str(&format!("{}{tag}{}{ct}\n", pad(depth), t.trim()));
                    k += 3;
                    continue;
                }
                if let Some(XTok::Close(cn, ct)) = toks.get(k + 1)
                    && cn == name
                {
                    out.push_str(&format!("{}{tag}{ct}\n", pad(depth)));
                    k += 2;
                    continue;
                }
                out.push_str(&format!("{}{tag}\n", pad(depth)));
                depth += 1;
            }
            XTok::Close(_, tag) => {
                depth = depth.saturating_sub(1);
                out.push_str(&format!("{}{tag}\n", pad(depth)));
            }
            XTok::SelfClose(tag) => out.push_str(&format!("{}{tag}\n", pad(depth))),
            XTok::Other(t) => {
                if matches!(toks.get(k.wrapping_sub(1)), Some(XTok::Open(n, _)) if html && RAW.contains(&n.to_ascii_lowercase().as_str())) {
                    // Raw element content: keep verbatim.
                    let trimmed = t.trim_matches(['\r', '\n']);
                    if !trimmed.trim().is_empty() {
                        out.push_str(trimmed);
                        out.push('\n');
                    }
                } else {
                    out.push_str(&format!("{}{}\n", pad(depth), t.trim()));
                }
            }
            XTok::Text(t) => {
                for line in t.lines() {
                    let l = line.trim();
                    if !l.is_empty() {
                        out.push_str(&format!("{}{l}\n", pad(depth)));
                    }
                }
            }
        }
        k += 1;
    }
    Ok(out)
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
