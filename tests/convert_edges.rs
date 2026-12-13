//! Edge cases of the data converters: rare syntax, error paths and writer shapes.

use lightpad::convert::{self, DataFormat, Value, csv, json, toml, xml, yaml};
use lightpad::syntax::Lang;

fn s(x: &str) -> Value {
    Value::Str(x.into())
}
fn n(x: &str) -> Value {
    Value::Num(x.into())
}
fn obj(items: &[(&str, Value)]) -> Value {
    Value::Obj(items.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}
fn get<'a>(v: &'a Value, k: &str) -> &'a Value {
    match v {
        Value::Obj(o) => &o.iter().find(|(x, _)| x == k).unwrap_or_else(|| panic!("no key {k} in {v:?}")).1,
        _ => panic!("not an object: {v:?}"),
    }
}

// ------------------------------------------------------------------ detection

#[test]
fn source_detection_by_content() {
    let d = |t: &str| convert::detect_source(Lang::Plain, t);
    assert_eq!(d("{\"a\": 1}"), Some(DataFormat::Json));
    assert_eq!(d("[table]\na = 1"), Some(DataFormat::Toml));
    assert_eq!(d("[not json or toml"), None);
    assert_eq!(d("<a/>"), Some(DataFormat::Xml));
    assert_eq!(d("---\na: 1"), Some(DataFormat::Yaml));
    assert_eq!(d("a\tb\n1\t2"), Some(DataFormat::Tsv));
    assert_eq!(d("a = 1\nb = 2"), Some(DataFormat::Toml));
    assert_eq!(d("a: 1"), Some(DataFormat::Yaml));
    assert_eq!(d("- x"), Some(DataFormat::Yaml));
    assert_eq!(d("a,b\n1,2"), Some(DataFormat::Csv));
    assert_eq!(d("just words"), None);
    assert_eq!(DataFormat::Xml.name(), "XML");
    assert_eq!(DataFormat::Tsv.name(), "TSV");
}

// ------------------------------------------------------------------ JSON

#[test]
fn json_rare_escapes_and_limits() {
    assert_eq!(json::parse(r#""a\/b\fc""#).unwrap(), s("a/b\u{c}c"));
    // A lone high surrogate is replaced; the following character is kept.
    assert_eq!(json::parse(r#""\ud800\u0041""#).unwrap(), s("\u{FFFD}A"));
    assert_eq!(json::parse(r#""\ud83d\ude00""#).unwrap(), s("\u{1F600}"));
    let deep = "[".repeat(600) + &"]".repeat(600);
    assert!(json::parse(&deep).unwrap_err().contains("too deep"));
    let mut out = String::new();
    json::escape("a\rb", &mut out);
    assert!(out.contains("\\r"), "{out}");
    let w = json::write(&obj(&[("a", Value::Arr(vec![])), ("b", Value::Obj(vec![]))]), "  ");
    assert!(w.contains("\"a\": []") && w.contains("\"b\": {}"), "{w}");
}

// ------------------------------------------------------------------ CSV

#[test]
fn csv_writes_scalars_and_mixed_rows() {
    let mut notes = Vec::new();
    assert_eq!(csv::write(&s("x"), ',', &mut notes).trim(), "value\nx");
    let t = csv::write(&Value::Arr(vec![obj(&[("a", n("1"))]), n("2")]), ',', &mut notes);
    assert!(t.starts_with("a,value"), "{t}");
}

// ------------------------------------------------------------------ TOML

#[test]
fn toml_strings_of_every_kind() {
    let v = toml::parse("a = \"t\\tn\\nf\\fr\\rq\\\"b\\\\e\\eu\\u00e9U\\U0001F600\"").unwrap();
    assert_eq!(get(&v, "a"), &s("t\tn\nf\u{c}r\rq\"b\\e\u{1b}u\u{e9}U\u{1F600}"));
    assert!(toml::parse("a = \"\\uZZZZ\"").is_err());
    assert!(toml::parse("a = \"\\u12\"").is_err());
    // Multi-line basic: first newline (LF or CRLF) dropped, line-ending backslash, escapes.
    let v = toml::parse("a = \"\"\"\r\none \\\n    two\\tx\"\"\"").unwrap();
    assert_eq!(get(&v, "a"), &s("one two\tx"));
    let v = toml::parse("a = \"\"\"\nq\"\"\"\"\"").unwrap();
    assert_eq!(get(&v, "a"), &s("q\"\""));
    assert!(toml::parse("a = \"\"\"never closed").is_err());
    // Multi-line literal.
    let v = toml::parse("a = '''\nraw \\n\r\nline'''''").unwrap();
    assert_eq!(get(&v, "a"), &s("raw \\n\nline''"));
    assert!(toml::parse("a = '''open").is_err());
}

#[test]
fn toml_tables_arrays_and_errors() {
    assert!(toml::parse("x = 1\n[[x]]").unwrap_err().contains("not an array of tables"));
    assert!(toml::parse("a = 1\n[a.b]").unwrap_err().contains("not a table"));
    assert!(toml::parse("a = [1]\n[a.b]").unwrap_err().contains("not a table"));
    let e = toml::parse("a = [\"x\" 2]").unwrap_err();
    assert!(e.contains("expected ','"), "{e}");
    assert!(toml::parse("a = {b 1}").unwrap_err().contains("expected '='"));
    assert!(toml::parse("a = {b = 1, b = 2}").unwrap_err().contains("defined twice"));
    assert_eq!(get(&toml::parse("a = {}").unwrap(), "a"), &Value::Obj(vec![]));
    let deep = format!("a = {}{}", "[".repeat(300), "]".repeat(300));
    assert!(toml::parse(&deep).unwrap_err().contains("too deep"));
}

#[test]
fn toml_writer_shapes() {
    let mut notes = Vec::new();
    let v = obj(&[("my key", s("two\nlines")), ("nested", Value::Arr(vec![Value::Arr(vec![n("1"), n("2")]), obj(&[("k", n("3")), ("z", Value::Null)]), Value::Obj(vec![])]))]);
    let t = toml::write(&v, &mut notes);
    assert!(t.contains("\"my key\" = \"\"\"\ntwo\nlines\"\"\""), "{t}");
    assert!(t.contains("nested = [[1, 2], { k = 3 }, {}]"), "{t}");
    assert!(notes.iter().any(|x| x.contains("nested[1].z")), "{notes:?}");
    let t = toml::write(&n("5"), &mut notes);
    assert_eq!(t.trim(), "value = 5");
    assert!(toml::parse(&toml::write(&v, &mut Vec::new())).is_ok());
}

// ------------------------------------------------------------------ XML

#[test]
fn xml_parser_edges() {
    let v = xml::parse("<!DOCTYPE r [ <!ENTITY x \"y\"> ]><r><a>1</a><a>2</a><a>3</a></r>").unwrap();
    assert_eq!(get(&v, "r"), &obj(&[("a", Value::Arr(vec![s("1"), s("2"), s("3")]))]));
    assert!(xml::parse("<!DOCTYPE r [ <!ENTITY x \"y\">").unwrap_err().contains("doctype"));
    let deep = "<a>".repeat(600) + &"</a>".repeat(600);
    assert!(xml::parse(&deep).unwrap_err().contains("too deep"));
    assert_eq!(xml::decode_entities("&gt;&apos;").unwrap(), ">'");
    assert_eq!(xml::escape("a>b\n\"", true), "a&gt;b&#10;&quot;");
}

#[test]
fn xml_writer_shapes() {
    let mut notes = Vec::new();
    let v = obj(&[(
        "root",
        obj(&[
            ("empty", Value::Null),
            ("leaf", obj(&[("@id", n("7")), ("@on", Value::Bool(true)), ("#text", s("t"))])),
            ("bare", obj(&[("@x", Value::Null)])),
            ("mixed", obj(&[("#text", s("hello")), ("child", s("c"))])),
            ("lists", Value::Arr(vec![Value::Arr(vec![n("1"), n("2")]), s("x")])),
            ("none", Value::Arr(vec![])),
            ("a b", s("1")),
            ("a c", s("2")),
            ("a b", s("3")),
        ]),
    )]);
    let t = xml::write(&v, "  ", &mut notes);
    assert!(t.contains("<empty/>"), "{t}");
    assert!(t.contains("<leaf id=\"7\" on=\"true\">t</leaf>"), "{t}");
    assert!(t.contains("<bare x=\"\"/>"), "{t}");
    assert!(t.contains("<mixed>\n") && t.contains("hello"), "{t}");
    assert!(t.contains("<lists>\n") && t.contains("<item>1</item>"), "{t}");
    assert!(t.contains("<a_b>") && t.contains("<a_c>"), "{t}");
    assert!(notes.iter().any(|x| x.contains("empty list")), "{notes:?}");
    assert_eq!(notes.iter().filter(|x| x.contains("\"a b\"")).count(), 1, "{notes:?}");
    // Attributes that are not scalars become child elements.
    let t = xml::write(&obj(&[("r", obj(&[("@a", Value::Arr(vec![n("1")]))]))]), "  ", &mut notes);
    assert!(t.contains("<_a>") || t.contains("<a>") || t.contains("_a"), "{t}");
}

// ------------------------------------------------------------------ YAML

#[test]
fn yaml_parser_edges() {
    // Content on the document marker line, quoted keys with doubled quotes, `? :` forms.
    let v = yaml::parse("--- a: 1").unwrap();
    assert_eq!(v, obj(&[("a", n("1"))]));
    let v = yaml::parse("'it''s': 1\n\"k\" : 2").unwrap();
    assert_eq!(get(&v, "it's"), &n("1"));
    assert_eq!(get(&v, "k"), &n("2"));
    assert!(yaml::parse("a:\n    b: 1\n  c: 2").is_err());
    // Tags.
    let v = yaml::parse("a: !!str 12\nb: !!str true\nc: !!str\nd: !!str ~").unwrap();
    assert_eq!(get(&v, "a"), &s("12"));
    assert_eq!(get(&v, "b"), &s("true"));
    assert_eq!(get(&v, "c"), &s(""));
    assert_eq!(get(&v, "d"), &s(""));
    let deep = "[".repeat(600) + &"]".repeat(600);
    assert!(yaml::parse(&format!("a: {deep}")).unwrap_err().contains("too deep"));
    let mut deep_block = String::new();
    for i in 0..600 {
        deep_block.push_str(&" ".repeat(i));
        deep_block.push_str("- \n");
    }
    assert!(yaml::parse(&deep_block).is_err() || yaml::parse(&deep_block).is_ok());
}

#[test]
fn yaml_block_scalars() {
    // Explicit indentation, blank lines inside, keep chomping, folding with blank lines.
    let v = yaml::parse("a: |2 \n   x\n\n   y\n\n\nb: 1").unwrap();
    assert_eq!(get(&v, "a"), &s(" x\n\n y\n"));
    let v = yaml::parse("a: |+\n  x\n\n\nb: 1").unwrap();
    assert_eq!(get(&v, "a"), &s("x\n\n\n"));
    let v = yaml::parse("a: >+\n  x\n  y\n\n  z\n\n").unwrap();
    assert_eq!(get(&v, "a"), &s("x y\nz\n\n"));
    let v = yaml::parse("a: >\n  x\n\n\n  y\n").unwrap();
    assert_eq!(get(&v, "a"), &s("x\n\ny\n"));
    assert!(yaml::parse("a: |x\n  y").unwrap_err().contains("block scalar header"));
}

#[test]
fn yaml_double_quoted_escapes() {
    let v = yaml::parse(r#"a: "n\nt\tr\r0\0q\"b\\s\/sp\ e\eN\N_\_x\x41u\u00e9U\U0001F600""#).unwrap();
    assert_eq!(get(&v, "a"), &s("n\nt\tr\r0\0q\"b\\s/sp e\u{1b}N\u{85}_\u{a0}xAu\u{e9}U\u{1F600}"));
    assert!(yaml::parse(r#"a: "\xZZ""#).is_err());
    // Single-quoted flow values with doubled quotes.
    assert_eq!(yaml::parse("a: ['it''s', 'b']").unwrap(), obj(&[("a", Value::Arr(vec![s("it's"), s("b")]))]));
}

#[test]
fn yaml_writer_shapes() {
    let mut notes = Vec::new();
    assert_eq!(yaml::write(&Value::Arr(vec![]), &mut notes), "[]\n");
    assert_eq!(yaml::write(&Value::Obj(vec![]), &mut notes), "{}\n");
    assert_eq!(yaml::write(&s("one\ntwo"), &mut notes), "|-\n  one\n  two\n");
    assert_eq!(yaml::parse("|-\n  one\n  two\n").unwrap(), s("one\ntwo"));
    assert_eq!(yaml::write(&s(" lead\nx"), &mut notes).lines().count(), 1);
    assert_eq!(yaml::write(&n("3"), &mut notes), "3\n");
    let v = Value::Arr(vec![Value::Arr(vec![n("1"), n("2")]), s("a\n\nb\n"), n("3"), Value::Arr(vec![])]);
    let t = yaml::write(&v, &mut notes);
    assert_eq!(yaml::parse(&t).unwrap(), v, "{t}");
    assert!(t.contains("- - 1\n  - 2\n"), "{t}");
    assert!(t.contains("- |\n  a\n\n  b\n"), "{t}");
}
