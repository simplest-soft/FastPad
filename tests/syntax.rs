mod common;

use common::Rng;
use lightpad::syntax::*;

/// Lexes lines and returns (text, token) pairs for every coloured span.
fn toks(lang: Lang, src: &str) -> Vec<(String, Tok)> {
    let mut state = 0;
    let mut out = Vec::new();
    for line in src.split('\n') {
        let mut spans = Vec::new();
        state = lex_line(lang, line, state, &mut spans);
        for s in spans {
            out.push((line[s.start as usize..s.end as usize].to_string(), s.tok));
        }
    }
    out
}

fn has(v: &[(String, Tok)], text: &str, tok: Tok) -> bool {
    v.iter().any(|(t, k)| t == text && *k == tok)
}

#[test]
fn golden_tokens_per_language() {
    use Tok::*;
    type Case<'a> = (Lang, &'a str, &'a [(&'a str, Tok)]);
    let cases: &[Case] = &[
        (
            Lang::C,
            "#include <stdio.h>\nint main(void) { return 0x1F; } // hi\n/* a\nb */",
            &[("#include", Preproc), ("int", Type), ("main", Function), ("return", Keyword), ("0x1F", Number), ("// hi", Comment), ("/* a", Comment), ("b */", Comment)],
        ),
        (Lang::Cpp, "auto s = R\"x(raw\nstill)x\"; nullptr", &[("auto", Type), ("R\"x(raw", String), ("still)x\"", String), ("nullptr", Constant)]),
        (Lang::CSharp, "var s = @\"a\n\"\"b\"; string t = $\"x\";", &[("var", Keyword), ("@\"a", String), ("\"\"b\"", String), ("string", Type)]),
        (Lang::Java, "@Override\npublic String s = \"\"\"\ntext\n\"\"\";", &[("@Override", Attribute), ("public", Keyword), ("String", Type), ("text", String)]),
        (Lang::Kotlin, "fun main() { val x: Int = 1 }", &[("fun", Keyword), ("main", Function), ("Int", Type), ("1", Number)]),
        (Lang::Go, "func f() string { return `a\nb` }", &[("func", Keyword), ("string", Type), ("`a", String), ("b`", String)]),
        (
            Lang::Rust,
            "fn f<'a>(x: &'a str) -> char { println!(\"{}\", r#\"q\"#); 'c' }\n/* a /* b */ c */ let",
            &[("fn", Keyword), ("'a", Variable), ("str", Type), ("println!", Function), ("r#\"q\"#", String), ("'c'", String), ("/* a /* b */ c */", Comment), ("let", Keyword)],
        ),
        (Lang::JavaScript, "const s = `a ${x}\nb`; // c\nlet t = 'q';", &[("const", Keyword), ("`a ${x}", String), ("b`", String), ("// c", Comment), ("'q'", String)]),
        (Lang::TypeScript, "interface A { x: number }", &[("interface", Keyword), ("number", Type)]),
        (
            Lang::Python,
            "@dec\ndef f(x):\n    s = '''a\nb'''\n    return rb'x' # c",
            &[("@dec", Attribute), ("def", Keyword), ("f", Function), ("'''a", String), ("b'''", String), ("rb'x'", String), ("# c", Comment)],
        ),
        (
            Lang::PowerShell,
            "$x = Get-Item -Path 'a''b' # c\n<# block\n#>\n@\"\nhere\n\"@\n$env:PATH",
            &[
                ("$x", Variable),
                ("Get-Item", Function),
                ("-Path", Attribute),
                ("'a''b'", String),
                ("# c", Comment),
                ("<# block", Comment),
                ("#>", Comment),
                ("here", String),
                ("\"@", String),
                ("$env:PATH", Variable),
            ],
        ),
        (
            Lang::Batch,
            "@echo off\nREM comment\n:label\nset X=%PATH% !Y!",
            &[("echo", Keyword), ("REM comment", Comment), (":label", Function), ("%PATH%", Variable), ("!Y!", Variable)],
        ),
        (Lang::Shell, "if [ -n \"$X\" ]; then echo ${Y}; fi # c", &[("if", Keyword), ("\"$X\"", String), ("${Y}", Variable), ("# c", Comment)]),
        (Lang::Sql, "SELECT name FROM t WHERE x = 'it''s' -- c", &[("SELECT", Keyword), ("FROM", Keyword), ("'it''s'", String), ("-- c", Comment)]),
        (Lang::Json, "{\"a\": [1, true, null, \"s\"]}", &[("\"a\"", Attribute), ("1", Number), ("true", Constant), ("\"s\"", String)]),
        (
            Lang::Xml,
            "<?xml version=\"1.0\"?>\n<a b='c'><!-- x\ny --><![CDATA[z]]>&amp;</a>",
            &[("<?xml", Tag), ("version", Attribute), ("\"1.0\"", String), ("<!-- x", Comment), ("y -->", Comment), ("&amp;", Escape), ("</a>", Tag)],
        ),
        (Lang::Html, "<script>\nlet x = 1;\n</script><style>a { color: red }</style>", &[("<script>", Tag), ("let", Keyword), ("</script><style>", Tag), ("color", Attribute)]),
        (
            Lang::Css,
            ".a #b { color: #fff; width: 10px } /* c */ @media x",
            &[(".a", Type), ("color", Attribute), ("#fff", Number), ("10px", Number), ("/* c */", Comment), ("@media", Keyword)],
        ),
        (
            Lang::Yaml,
            "key: value # c\nlist:\n  - 1\n  - true\ntext: |\n  block\n  more\nnext: &a *b",
            &[("key", Attribute), ("# c", Comment), ("1", Number), ("true", Constant), ("  block", String), ("  more", String), ("next", Attribute), ("&a", Variable)],
        ),
        (
            Lang::Toml,
            "[table]\nkey = \"v\" # c\nn = 1_000\nm = \"\"\"\nx\n\"\"\"",
            &[("[table]", Tag), ("key", Attribute), ("\"v\"", String), ("# c", Comment), ("1_000", Number), ("x", String)],
        ),
        (Lang::Ini, "[s]\n; c\nk = 1\nb = true", &[("[s]", Tag), ("; c", Comment), ("k ", Attribute), ("1", Number), ("true", Constant)]),
        (
            Lang::Markdown,
            "# Title\n*em* `code` [l](u)\n```\nfn x\n```\n- [ ] task\n> quote",
            &[("# Title", Heading), ("*em*", Emphasis), ("`code`", Code), ("[l](u)", Link), ("fn x", Code), ("- [ ]", Keyword), ("> ", Keyword)],
        ),
        (Lang::Csv, "a,\"b\nc\",d", &[("a", Normal), (",", Punct), ("d", String)]),
        (Lang::Tsv, "a\tb", &[("b", Keyword)]),
    ];
    for (lang, src, expect) in cases {
        let v = toks(*lang, src);
        for (text, tok) in expect.iter() {
            if *tok == Normal {
                assert!(!v.iter().any(|(t, _)| t == text), "{lang:?}: {text:?} should be uncoloured in {v:?}");
                continue;
            }
            assert!(has(&v, text, *tok), "{lang:?}: expected {text:?} as {tok:?}, got {v:?}");
        }
    }
}

#[test]
fn random_input_never_panics_and_spans_are_valid() {
    let mut rng = Rng(42);
    let alphabet: Vec<char> = "abc019 \t\"'`#/*\\<>!-{}[]()@$%:;=,.|&?~_\r\u{e9}\u{1F600}rRbL".chars().collect();
    for &lang in ALL_LANGS.iter() {
        for _ in 0..300 {
            let len = rng.below(60) as usize;
            let line: String = (0..len).map(|_| alphabet[rng.below(alphabet.len() as u64) as usize]).collect();
            let state = rng.below(256) as u8;
            let mut spans = Vec::new();
            lex_line(lang, &line, state, &mut spans);
            let mut prev = 0;
            for s in &spans {
                assert!(s.start < s.end, "{lang:?} {line:?} {spans:?}");
                assert!(s.start >= prev, "{lang:?} {line:?} {spans:?}");
                assert!((s.end as usize) <= line.len());
                assert!(line.is_char_boundary(s.start as usize) && line.is_char_boundary(s.end as usize), "{lang:?} {line:?}");
                prev = s.end;
            }
        }
    }
}

#[test]
fn detection_by_name_and_content() {
    assert_eq!(Lang::from_file_name("C:\\x\\main.RS"), Some(Lang::Rust));
    assert_eq!(Lang::from_file_name("Dockerfile"), Some(Lang::Shell));
    assert_eq!(Lang::from_file_name("dockerfile.dev"), Some(Lang::Shell));
    assert_eq!(Lang::from_file_name(".gitignore"), Some(Lang::Plain));
    assert_eq!(Lang::from_file_name("a.unknownext"), None);
    assert_eq!(Lang::from_file_name("noext"), None);
    assert_eq!(Lang::from_content("#!/usr/bin/env python3\n"), Some(Lang::Python));
    assert_eq!(Lang::from_content("#!/bin/bash"), Some(Lang::Shell));
    assert_eq!(Lang::from_content("#!/usr/bin/env node"), Some(Lang::JavaScript));
    assert_eq!(Lang::from_content("#!/usr/bin/env pwsh"), Some(Lang::PowerShell));
    assert_eq!(Lang::from_content("<?xml version='1.0'?><a/>"), Some(Lang::Xml));
    assert_eq!(Lang::from_content("<!DOCTYPE html><html>"), Some(Lang::Html));
    assert_eq!(Lang::from_content("{\"a\": 1}"), Some(Lang::Json));
    assert_eq!(Lang::from_content("[1, 2]"), Some(Lang::Json));
    assert_eq!(Lang::from_content("{ a = 1; }"), None);
    assert_eq!(Lang::from_content("---\na: 1"), Some(Lang::Yaml));
    assert_eq!(Lang::from_content("@echo off"), Some(Lang::Batch));
    assert_eq!(Lang::from_content("<a>x</a>"), Some(Lang::Xml));
    assert_eq!(Lang::from_content("hello"), None);
    assert_eq!(Lang::from_content("  "), None);
    assert_eq!(Lang::detect(Some("x.txt"), "{\"a\":1}"), Lang::Plain);
    assert_eq!(Lang::detect(None, "{\"a\":1}"), Lang::Json);
    assert_eq!(Lang::detect(None, "x"), Lang::Plain);
    for l in ALL_LANGS {
        assert_eq!(Lang::from_id(l.id()), Some(l));
        assert!(!l.name().is_empty());
    }
    assert_eq!(Lang::from_id("C#"), Some(Lang::CSharp));
    assert_eq!(Lang::from_id("nope"), None);
}

#[test]
fn highlighter_checkpoints_and_invalidation() {
    let mut text = String::new();
    for i in 0..300 {
        if i == 10 {
            text.push_str("/* start\n");
        } else if i == 200 {
            text.push_str("end */\n");
        } else {
            text.push_str("int x = 1;\n");
        }
    }
    let rope = ropey::Rope::from_str(&text);
    let mut h = Highlighter::new(Lang::C);
    assert_eq!(h.state_at(&rope, 100), None);
    assert!(!h.catch_up(&rope, 250, 10));
    assert!(h.catch_up(&rope, 250, usize::MAX));
    assert_eq!(h.state_at(&rope, 100), Some(1));
    assert_eq!(h.state_at(&rope, 250), Some(0));
    h.invalidate_from(100);
    assert_eq!(h.valid_lines(), 64);
    assert_eq!(h.state_at(&rope, 150), None);
    h.set_lang(Lang::Python);
    assert_eq!(h.valid_lines(), 0);
    let lines = ["int a; /* x", "y */ int b;"];
    let mut h = Highlighter::new(Lang::C);
    let spans = h.highlight_lines(&lines, 0);
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[1][0].tok, Tok::Comment);
    let long = "x".repeat(5000);
    assert!(h.highlight_lines(&[&long], 0)[0].is_empty());
    let _ = &mut h;
}
