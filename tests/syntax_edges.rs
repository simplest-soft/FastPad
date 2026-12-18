//! Rare paths of language detection and the line lexers.

use lightpad::syntax::*;
use ropey::Rope;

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

fn check(lang: Lang, src: &str, want: &[(&str, Tok)]) {
    let got = toks(lang, src);
    for (t, k) in want {
        assert!(got.iter().any(|(gt, gk)| gt == t && gk == k), "{lang:?}: no {t:?} as {k:?} in {got:?}");
    }
}

#[test]
fn language_ids_and_file_names() {
    for (id, lang) in [
        ("TXT", Lang::Plain),
        ("c++", Lang::Cpp),
        ("c#", Lang::CSharp),
        ("cs", Lang::CSharp),
        ("js", Lang::JavaScript),
        ("ts", Lang::TypeScript),
        ("py", Lang::Python),
        ("pwsh", Lang::PowerShell),
        ("cmd", Lang::Batch),
        ("zsh", Lang::Shell),
        ("md", Lang::Markdown),
        ("yml", Lang::Yaml),
        ("less", Lang::Css),
        ("rs", Lang::Rust),
        ("kt", Lang::Kotlin),
    ] {
        assert_eq!(Lang::from_id(id), Some(lang), "{id}");
    }
    assert_eq!(Lang::from_id("klingon"), None);
    let names = [
        ("Dockerfile", Lang::Shell),
        ("dockerfile.dev", Lang::Shell),
        ("C:\\x\\.gitconfig", Lang::Ini),
        ("Cargo.lock", Lang::Toml),
        (".gitignore", Lang::Plain),
        ("a.h", Lang::C),
        ("a.hpp", Lang::Cpp),
        ("a.csx", Lang::CSharp),
        ("A.java", Lang::Java),
        ("b.kts", Lang::Kotlin),
        ("m.go", Lang::Go),
        ("x.mjs", Lang::JavaScript),
        ("x.tsx", Lang::TypeScript),
        ("x.pyw", Lang::Python),
        ("m.psm1", Lang::PowerShell),
        ("r.bat", Lang::Batch),
        ("r.ksh", Lang::Shell),
        ("q.sql", Lang::Sql),
        ("n.ipynb", Lang::Json),
        ("p.csproj", Lang::Xml),
        ("v.vue", Lang::Html),
        ("s.scss", Lang::Css),
        ("c.yaml", Lang::Yaml),
        ("c.toml", Lang::Toml),
        ("c.reg", Lang::Ini),
        ("r.markdown", Lang::Markdown),
        ("d.csv", Lang::Csv),
        ("d.tab", Lang::Tsv),
        ("x.log", Lang::Plain),
    ];
    for (n, lang) in names {
        assert_eq!(Lang::from_file_name(n), Some(lang), "{n}");
    }
    assert_eq!(Lang::from_file_name("noext"), None);
    assert_eq!(Lang::from_file_name("a.zzz"), None);
}

#[test]
fn json_detection_edges() {
    assert_eq!(Lang::from_content(r#"{"a\"b": "c\\"}"#), Some(Lang::Json));
    assert_eq!(Lang::from_content("[1]]"), None);
}

#[test]
fn highlighter_past_the_end_and_long_lines() {
    let rope = Rope::from_str(&"x\n".repeat(10));
    let mut h = Highlighter::new(Lang::C);
    assert!(h.catch_up(&rope, 1000, usize::MAX));
    // Very long lines are not lexed, so a comment opened there does not carry over.
    let long = format!("/*{}\nint x;\n", "a".repeat(5000));
    let rope = Rope::from_str(&long.repeat(70));
    let mut h = Highlighter::new(Lang::C);
    assert!(h.catch_up(&rope, 200, usize::MAX));
}

#[test]
fn generic_lexer_edges() {
    use Tok::*;
    check(Lang::C, "x = 1e+5;\n  #  include <a.h>", &[("1e+5", Number), ("#  include", Preproc)]);
    check(Lang::Cpp, "auto s = R\"(x)\"; int y;", &[("R\"(x)\"", String), ("int", Type)]);
    check(Lang::CSharp, "var s = @\"x\" + \"\"\"t\"\"\"; int y;", &[("@\"x\"", String), ("\"\"\"t\"\"\"", String), ("int", Type)]);
    check(Lang::PowerShell, "<# c #> $a = @\"  \nbody\n\"@", &[("<# c #>", Comment), ("$a", Variable), ("body", String)]);
    check(Lang::Python, "s = f\"\"\"a\nb\"\"\"\nx = 1", &[("f\"\"\"a", String), ("b\"\"\"", String), ("1", Number)]);
    check(Lang::Sql, "SELECT 'it''s' FROM t", &[("SELECT", Keyword), ("'it''s'", String)]);
}

#[test]
fn data_format_lexer_edges() {
    use Tok::*;
    let j = toks(Lang::Json, "{\"a\": undefined, \"b\": true}");
    assert!(j.iter().all(|(t, _)| t != "undefined"), "{j:?}");
    assert!(j.contains(&("true".to_string(), Constant)));
    check(Lang::Yaml, "---\na: 1\n...", &[("---", Keyword), ("...", Keyword)]);
    check(Lang::Toml, "a = \"\"\"x\"\"\"\nb = true\nc = 'q'", &[("\"\"\"x\"\"\"", String), ("true", Constant)]);
}

#[test]
fn markdown_lexer_edges() {
    use Tok::*;
    let src = "<!-- a\nb --> after\n```js x```\n    code\n- - -\n<!-- open\nstill\n-->\n~~gone~~ [a][b] see https://e.org/x\n[ref]: http://x";
    check(
        Lang::Markdown,
        src,
        &[
            ("b -->", Comment),
            ("```js x```", Code),
            ("    code", Code),
            ("- - -", Punct),
            ("<!-- open", Comment),
            ("~~gone~~", Comment),
            ("[ref]:", Link),
            ("[a][b]", Link),
            ("https://e.org/x", Link),
        ],
    );
    check(Lang::Batch, "echo %%a %~dp0", &[("%%a", Variable), ("%~dp0", Variable)]);
    // A tilde fence stays open until a tilde fence closes it.
    check(Lang::Markdown, "~~~ py\n# not a heading\n```\n~~~\n# Title", &[("# not a heading", Code), ("```", Code), ("# Title", Heading)]);
}
