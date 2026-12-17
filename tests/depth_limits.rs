//! The deepest input each parser accepts must parse, convert to every format and format on a
//! worker thread's stack (`WORKER_STACK`), even in a debug build; one level more is an error,
//! not a crash. The parsers and writers recurse up to these limits, so a change that makes their
//! stack frames bigger fails here instead of crashing the app on a deeply nested file.

use lightpad::app::work::{FormatKind, WORKER_STACK};
use lightpad::convert::{DataFormat, convert};
use lightpad::format::format_text;
use lightpad::markdown;
use lightpad::syntax::Lang;
use std::collections::BTreeMap;

const ALL: [DataFormat; 6] = [DataFormat::Json, DataFormat::Yaml, DataFormat::Xml, DataFormat::Csv, DataFormat::Tsv, DataFormat::Toml];

/// Runs `f` on a thread with the given stack, as the app does.
fn on_stack(size: usize, f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(size).spawn(f).unwrap().join().unwrap();
}

/// Converts `text` to every format on a worker stack. Each must succeed, except TOML, which
/// cannot hold everything (a top-level list, nulls).
fn converts_everywhere(from: DataFormat, text: String) {
    on_stack(WORKER_STACK, move || {
        for to in ALL {
            let r = convert(&text, from, to, "  ");
            assert!(r.is_ok() || to == DataFormat::Toml, "{from:?} -> {to:?}: {:?}", r.err());
        }
    });
}

/// `text` is rejected as too deep, on a worker stack.
fn too_deep(from: DataFormat, text: String) {
    on_stack(WORKER_STACK, move || {
        let e = convert(&text, from, DataFormat::Json, "  ").unwrap_err();
        assert!(e.contains("too deep"), "{from:?}: {e}");
    });
}

fn nested(open: &str, inner: &str, close: &str, n: usize) -> String {
    open.repeat(n) + inner + &close.repeat(n)
}

/// A block YAML mapping nested `n` deep.
fn yaml_block(n: usize) -> String {
    let mut s: String = (0..n).map(|i| format!("{}a:\n", " ".repeat(i))).collect();
    s.push_str(&" ".repeat(n));
    s.push_str("b: 1\n");
    s
}

#[test]
fn json_at_the_limit() {
    // 512 levels: the object around the arrays is one.
    converts_everywhere(DataFormat::Json, format!("{{\"a\":{}}}", nested("[", "", "]", 511)));
    converts_everywhere(DataFormat::Json, nested("{\"a\":", "1", "}", 512));
    too_deep(DataFormat::Json, nested("[", "", "]", 513));
}

#[test]
fn xml_at_the_limit() {
    converts_everywhere(DataFormat::Xml, nested("<a>", "x", "</a>", 512));
    too_deep(DataFormat::Xml, nested("<a>", "x", "</a>", 513));
}

#[test]
fn yaml_at_the_limit() {
    converts_everywhere(DataFormat::Yaml, format!("a: {}", nested("[", "", "]", 250)));
    converts_everywhere(DataFormat::Yaml, yaml_block(250));
    too_deep(DataFormat::Yaml, format!("a: {}", nested("[", "", "]", 600)));
}

#[test]
fn toml_at_the_limit() {
    converts_everywhere(DataFormat::Toml, format!("a = {}", nested("[", "1", "]", 250)));
    converts_everywhere(DataFormat::Toml, format!("a = {}", nested("{b = ", "1", "}", 250)));
    too_deep(DataFormat::Toml, format!("a = {}", nested("[", "1", "]", 600)));
}

#[test]
fn format_at_the_limit() {
    on_stack(WORKER_STACK, || {
        let fmt = |lang, text: &str, kind| format_text(lang, text, kind, "  ", &BTreeMap::new(), None, None);
        let json = nested("[", "", "]", 512);
        let xml = nested("<a>", "x", "</a>", 512);
        for kind in [FormatKind::Format, FormatKind::Minify] {
            assert!(fmt(Lang::Json, &json, kind).is_ok());
            assert!(fmt(Lang::Xml, &xml, kind).is_ok());
        }
        assert!(fmt(Lang::Yaml, &yaml_block(250), FormatKind::Format).is_ok());
    });
}

#[test]
fn markdown_deeply_nested_on_the_ui_stack() {
    // The preview parses on the UI thread (1 MiB); its nesting limits are 64 blocks, 16 inline.
    on_stack(1 << 20, || {
        let quotes = format!("{}x", "> ".repeat(100));
        let lists: String = (0..100).map(|i| format!("{}- x\n", "  ".repeat(i))).collect();
        let emphasis = nested("*_", "x", "_*", 40);
        let links = nested("[", "x", "](u)", 40);
        for t in [quotes, lists, emphasis, links] {
            assert!(!markdown::parse(&t).is_empty());
        }
    });
}
