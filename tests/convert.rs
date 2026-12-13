//! Data conversion: round trips, every format pair, the known traps, and fuzzing.

use lightpad::convert::{self, DataFormat, Value, csv, json, toml, xml, yaml};

const ALL: [DataFormat; 6] = [DataFormat::Json, DataFormat::Yaml, DataFormat::Xml, DataFormat::Csv, DataFormat::Tsv, DataFormat::Toml];

fn s(x: &str) -> Value {
    Value::Str(x.into())
}
fn n(x: &str) -> Value {
    Value::Num(x.into())
}
fn obj(items: &[(&str, Value)]) -> Value {
    Value::Obj(items.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}

// ------------------------------------------------------------------ JSON

#[test]
fn json_keeps_order_numbers_and_accepts_jsonc() {
    let v = json::parse("{\n // c\n \"z\": 0.1, /* x */ \"a\": 12345678901234567890, \"m\": [1.0, -2e5,],\n}").unwrap();
    assert_eq!(v, obj(&[("z", n("0.1")), ("a", n("12345678901234567890")), ("m", Value::Arr(vec![n("1.0"), n("-2e5")]))]));
    assert_eq!(json::write(&v, ""), r#"{"z":0.1,"a":12345678901234567890,"m":[1.0,-2e5]}"#);
    assert_eq!(json::write(&v, "  "), "{\n  \"z\": 0.1,\n  \"a\": 12345678901234567890,\n  \"m\": [\n    1.0,\n    -2e5\n  ]\n}\n");
}

#[test]
fn json_strings_escapes_and_duplicates() {
    let v = json::parse(r#"{"k": "a\"b\\c\n\u00e9\ud83d\ude00", "k": 2}"#).unwrap();
    assert_eq!(v, obj(&[("k", n("2"))]));
    let v = json::parse(r#""a\"b\\c\n\u00e9\ud83d\ude00\t""#).unwrap();
    assert_eq!(v, s("a\"b\\c\né😀\t"));
    assert_eq!(json::write(&v, ""), r#""a\"b\\c\né😀\t""#);
    let mut out = String::new();
    json::escape("\u{1}", &mut out);
    assert_eq!(out, "\"\\u0001\"");
}

#[test]
fn json_errors_have_positions() {
    for bad in ["{", "[1,", "{\"a\" 1}", "tru", "01", "1.", "\"abc", "[1] x", "{\"a\":}", "\"\\x\"", "-"] {
        let e = json::parse(bad).unwrap_err();
        assert!(e.contains("line"), "{bad}: {e}");
    }
    assert!(json::parse("").unwrap_err().contains("empty"));
    let deep = "[".repeat(600) + &"]".repeat(600);
    assert!(json::parse(&deep).is_err());
}

#[test]
fn json_number_validation_and_normalization() {
    for ok in ["0", "-0", "1.5", "1e10", "-1.5E-3", "123"] {
        assert!(convert::is_json_number(ok), "{ok}");
    }
    for bad in ["007", "+1", ".5", "5.", "0x10", "1e", "", "-", "NaN", "inf"] {
        assert!(!convert::is_json_number(bad), "{bad}");
    }
    assert_eq!(convert::normalize_number("+1").as_deref(), Some("1"));
    assert_eq!(convert::normalize_number("0x1F").as_deref(), Some("31"));
    assert_eq!(convert::normalize_number("0o17").as_deref(), Some("15"));
    assert_eq!(convert::normalize_number("0b101").as_deref(), Some("5"));
    assert_eq!(convert::normalize_number("1_000").as_deref(), Some("1000"));
    assert_eq!(convert::normalize_number(".5").as_deref(), Some("0.5"));
    assert_eq!(convert::normalize_number("5.").as_deref(), Some("5.0"));
    assert_eq!(convert::normalize_number("007"), None);
    assert_eq!(convert::normalize_number("abc"), None);
}

// ------------------------------------------------------------------ YAML

#[test]
fn yaml_core_schema_scalars() {
    let v = yaml::parse("a: yes\nb: true\nc: ~\nd: 0x1F\ne: 1_000\nf: 1.5\ng: '007'\nh: 007\ni: .inf\nj: null\nk: \"x\\ty\"\nl: on\n").unwrap();
    assert_eq!(
        v,
        obj(&[
            ("a", s("yes")),
            ("b", Value::Bool(true)),
            ("c", Value::Null),
            ("d", n("31")),
            ("e", n("1000")),
            ("f", n("1.5")),
            ("g", s("007")),
            // Leading zeros are kept as text rather than silently becoming 7.
            ("h", s("007")),
            ("i", s(".inf")),
            ("j", Value::Null),
            ("k", s("x\ty")),
            ("l", s("on")),
        ])
    );
}

#[test]
fn yaml_blocks_sequences_flow_and_anchors() {
    let src = "\
# comment
name: demo
list:
  - 1
  - two
  - k: v
    k2: [a, b, {c: d}]
nested:
  deeper:
    x: 1
base: &b
  p: 1
copy: *b
lit: |
  line 1
  line 2
fold: >-
  folded
  text
empty_list: []
empty_obj: {}
";
    let v = yaml::parse(src).unwrap();
    let Value::Obj(items) = &v else { panic!() };
    let get = |k: &str| items.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap();
    assert_eq!(get("name"), s("demo"));
    assert_eq!(get("list"), Value::Arr(vec![n("1"), s("two"), obj(&[("k", s("v")), ("k2", Value::Arr(vec![s("a"), s("b"), obj(&[("c", s("d"))])]))])]));
    assert_eq!(get("nested"), obj(&[("deeper", obj(&[("x", n("1"))]))]));
    assert_eq!(get("copy"), get("base"));
    assert_eq!(get("lit"), s("line 1\nline 2\n"));
    assert_eq!(get("fold"), s("folded text"));
    assert_eq!(get("empty_list"), Value::Arr(vec![]));
    assert_eq!(get("empty_obj"), Value::Obj(vec![]));
}

#[test]
fn yaml_multiple_documents_become_a_list() {
    let v = yaml::parse("---\na: 1\n---\nb: 2\n...\n").unwrap();
    assert_eq!(v, Value::Arr(vec![obj(&[("a", n("1"))]), obj(&[("b", n("2"))])]));
}

#[test]
fn yaml_writer_quotes_what_readers_would_misread() {
    let v = obj(&[
        ("a", s("yes")),
        ("b", s("No")),
        ("c", s("007")),
        ("d", s("true")),
        ("e", s("null")),
        ("f", s("1.5")),
        ("g", s("x: y")),
        ("h", s("- item")),
        ("i", s("")),
        ("j", s("plain text")),
        ("k", s("two\nlines")),
        ("l", n("3")),
        ("m", Value::Null),
    ]);
    let mut notes = vec![];
    let out = yaml::write(&v, &mut notes);
    assert!(out.contains("a: \"yes\"\n"), "{out}");
    assert!(out.contains("b: \"No\"\n"), "{out}");
    assert!(out.contains("c: \"007\"\n"), "{out}");
    assert!(out.contains("d: \"true\"\n"), "{out}");
    assert!(out.contains("e: \"null\"\n"), "{out}");
    assert!(out.contains("f: \"1.5\"\n"), "{out}");
    assert!(out.contains("g: \"x: y\"\n"), "{out}");
    assert!(out.contains("h: \"- item\"\n"), "{out}");
    assert!(out.contains("i: \"\"\n"), "{out}");
    assert!(out.contains("j: plain text\n"), "{out}");
    assert!(out.contains("k: |-\n  two\n  lines\n"), "{out}");
    assert!(out.contains("l: 3\n"), "{out}");
    assert!(out.contains("m: null\n"), "{out}");
    // And it reads back identically.
    assert_eq!(yaml::parse(&out).unwrap(), v);
}

#[test]
fn yaml_needs_quotes_cases() {
    for q in ["yes", "off", "~", "007", "0x10", "1e3", " lead", "trail ", "#x", "a #b", "@x", "-", "[x"] {
        assert!(yaml::needs_quotes(q), "{q}");
    }
    for p in ["hello", "hello world", "a-b", "x.y", "über"] {
        assert!(!yaml::needs_quotes(p), "{p}");
    }
}

#[test]
fn yaml_errors() {
    for bad in ["a: [1, 2", "a: {b", "a: 'x", "a: \"x", "- a\nb: c", "x: *nope"] {
        assert!(yaml::parse(bad).is_err(), "{bad:?}");
    }
}

// ------------------------------------------------------------------ XML

#[test]
fn xml_attributes_text_and_repeated_elements() {
    let v =
        xml::parse("<?xml version=\"1.0\"?>\n<!DOCTYPE r>\n<r id=\"1\"><item>a</item><item>b &amp; c</item><note lang=\"en\">hi<b/></note><x><![CDATA[<raw>]]></x></r>").unwrap();
    assert_eq!(
        v,
        obj(&[(
            "r",
            obj(&[
                ("@id", s("1")),
                ("item", Value::Arr(vec![s("a"), s("b & c")])),
                // Text next to child elements is collected under #text, after the children.
                ("note", obj(&[("@lang", s("en")), ("b", Value::Null), ("#text", s("hi"))])),
                ("x", s("<raw>")),
            ])
        )])
    );
}

#[test]
fn xml_writer_roots_lists_and_names() {
    let mut notes = vec![];
    let out = xml::write(&obj(&[("a", n("1")), ("b", Value::Arr(vec![s("x"), s("y<")]))]), "  ", &mut notes);
    assert_eq!(out, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<root>\n  <a>1</a>\n  <b>x</b>\n  <b>y&lt;</b>\n</root>\n");
    let mut notes = vec![];
    let out = xml::write(&obj(&[("1bad name", s("v"))]), "  ", &mut notes);
    assert!(!notes.is_empty());
    assert!(xml::parse(&out).is_ok(), "{out}");
    assert_eq!(xml::decode_entities("&lt;&#65;&#x42;&quot;").unwrap(), "<AB\"");
    assert!(xml::decode_entities("&bogus;").is_err());
    assert_eq!(xml::escape("a\"<&", true), "a&quot;&lt;&amp;");
}

#[test]
fn xml_errors() {
    for bad in ["<a>", "<a></b>", "<a x=1/>", "", "<a/><b/>", "<a>&nope;</a>", "<!-- x"] {
        assert!(xml::parse(bad).is_err(), "{bad:?}");
    }
}

// ------------------------------------------------------------------ CSV / TSV

#[test]
fn csv_quotes_delimiters_and_inference() {
    assert_eq!(csv::detect_delimiter("a;b;c\n1;2;3"), ';');
    assert_eq!(csv::detect_delimiter("a\tb\n1\t2"), '\t');
    assert_eq!(csv::detect_delimiter("a|b\n1|2"), '|');
    assert_eq!(csv::detect_delimiter("a,b\n1,2"), ',');
    let v = csv::parse("id,name,note,ok\r\n007,\"Smith, J\",\"say \"\"hi\"\"\nthere\",true\r\n1.5,,x,false\n", None).unwrap();
    assert_eq!(
        v,
        Value::Arr(vec![
            obj(&[("id", s("007")), ("name", s("Smith, J")), ("note", s("say \"hi\"\nthere")), ("ok", Value::Bool(true))]),
            obj(&[("id", n("1.5")), ("name", s("")), ("note", s("x")), ("ok", Value::Bool(false))]),
        ])
    );
    assert!(csv::parse("a,b\n\"unterminated", None).is_err());
    // Duplicate and empty header names become unique.
    let v = csv::parse("a,a,\n1,2,3", None).unwrap();
    let Value::Arr(rows) = v else { panic!() };
    let Value::Obj(cols) = &rows[0] else { panic!() };
    let names: Vec<&str> = cols.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(names.len(), 3);
    assert!(names[0] != names[1] && names[1] != names[2]);
}

#[test]
fn csv_writer_flattens_and_unions_columns() {
    let v = Value::Arr(vec![obj(&[("a", n("1")), ("o", obj(&[("x", s("p"))]))]), obj(&[("b", s("q,r")), ("l", Value::Arr(vec![n("1"), n("2")])), ("a", Value::Null)])]);
    let mut notes = vec![];
    let out = csv::write(&v, ',', &mut notes);
    assert_eq!(out, "a,o.x,b,l\n1,p,,\n,,\"q,r\",\"[1,2]\"\n");
    let out = csv::write(&v, '\t', &mut notes);
    assert!(out.starts_with("a\to.x\tb\tl\n"));
    // A single object becomes one row; a scalar one cell.
    let out = csv::write(&obj(&[("k", s("v"))]), ',', &mut notes);
    assert_eq!(out, "k\nv\n");
}

// ------------------------------------------------------------------ TOML

#[test]
fn toml_tables_arrays_and_strings() {
    let src = r#"
# top
title = "T"
num = 1_000
hex = 0xff
flt = +1.5e3
dt = 1979-05-27T07:32:00Z
inf = inf
lit = 'C:\path'
multi = """
a
b"""
arr = [1, 2, [3, "x"], ]
inline = { a = 1, b.c = 2 }
"quoted key" = true
dotted.key = "d"

[server]
host = "h"

[server.sub]
port = 80

[[items]]
n = 1

[[items]]
n = 2
"#;
    let v = toml::parse(src).unwrap();
    let Value::Obj(items) = &v else { panic!() };
    let get = |k: &str| items.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_else(|| panic!("{k}"));
    assert_eq!(get("title"), s("T"));
    assert_eq!(get("num"), n("1000"));
    assert_eq!(get("hex"), n("255"));
    assert_eq!(get("flt"), n("1.5e3"));
    assert_eq!(get("dt"), s("1979-05-27T07:32:00Z"));
    assert_eq!(get("inf"), s("inf"));
    assert_eq!(get("lit"), s(r"C:\path"));
    assert_eq!(get("multi"), s("a\nb"));
    assert_eq!(get("arr"), Value::Arr(vec![n("1"), n("2"), Value::Arr(vec![n("3"), s("x")])]));
    assert_eq!(get("inline"), obj(&[("a", n("1")), ("b", obj(&[("c", n("2"))]))]));
    assert_eq!(get("quoted key"), Value::Bool(true));
    assert_eq!(get("dotted"), obj(&[("key", s("d"))]));
    assert_eq!(get("server"), obj(&[("host", s("h")), ("sub", obj(&[("port", n("80"))]))]));
    assert_eq!(get("items"), Value::Arr(vec![obj(&[("n", n("1"))]), obj(&[("n", n("2"))])]));
}

#[test]
fn toml_writer_drops_nulls_with_a_note_and_wraps_lists() {
    let mut notes = vec![];
    let out = toml::write(&obj(&[("a", Value::Null), ("b", n("1")), ("t", obj(&[("x", s("y"))]))]), &mut notes);
    assert!(!out.contains("a ="), "{out}");
    assert!(out.contains("b = 1"), "{out}");
    assert!(out.contains("[t]"), "{out}");
    assert!(notes.iter().any(|n| n.contains("null")), "{notes:?}");
    let mut notes = vec![];
    let out = toml::write(&Value::Arr(vec![obj(&[("k", n("1"))])]), &mut notes);
    assert!(out.contains("[[items]]"), "{out}");
    assert_eq!(toml::parse(&out).unwrap(), obj(&[("items", Value::Arr(vec![obj(&[("k", n("1"))])]))]));
}

#[test]
fn toml_errors() {
    for bad in ["a = ", "a = \"x", "[t", "a = 1\na = 2", "= 1", "a = [1,", "a = {b = 1", "a = 0x", "[a]\n[a]"] {
        assert!(toml::parse(bad).is_err(), "{bad:?}");
    }
}

// ------------------------------------------------------------------ across formats

fn fixture() -> Value {
    Value::Arr(vec![
        obj(&[("id", n("1")), ("name", s("Ann")), ("score", n("0.1")), ("big", n("12345678901234567890")), ("zip", s("007")), ("ok", Value::Bool(true))]),
        obj(&[("id", n("2")), ("name", s("Bo, Jr.")), ("score", n("2.50")), ("big", n("-3")), ("zip", s("yes")), ("ok", Value::Bool(false))]),
    ])
}

/// XML values are text, and CSV has no nested types; compare what each format can carry.
fn comparable(v: &Value, f: DataFormat) -> Value {
    match (v, f) {
        (Value::Num(x), DataFormat::Xml) => s(x),
        (Value::Bool(b), DataFormat::Xml) => s(if *b { "true" } else { "false" }),
        (Value::Arr(a), _) => Value::Arr(a.iter().map(|x| comparable(x, f)).collect()),
        (Value::Obj(o), _) => Value::Obj(o.iter().map(|(k, x)| (k.clone(), comparable(x, f))).collect()),
        _ => v.clone(),
    }
}

/// The XML writer wraps a list in <root><item>..., so unwrap it again for comparison.
fn unwrap_xml(v: Value) -> Value {
    if let Value::Obj(o) = &v
        && o.len() == 1
        && let Value::Obj(inner) = &o[0].1
        && inner.len() == 1
    {
        return inner[0].1.clone();
    }
    v
}

#[test]
fn every_format_round_trips_the_fixture() {
    for f in ALL {
        let (text, notes) = convert::write(&fixture(), f, "  ");
        let back = convert::parse(&text, f).unwrap_or_else(|e| panic!("{}: {e}\n{text}", f.name()));
        let back = if f == DataFormat::Xml {
            unwrap_xml(back)
        } else if f == DataFormat::Toml {
            toml_items(back)
        } else {
            back
        };
        assert_eq!(back, comparable(&fixture(), f), "{}:\n{text}\nnotes: {notes:?}", f.name());
    }
}

fn toml_items(v: Value) -> Value {
    if let Value::Obj(o) = &v
        && o.len() == 1
        && o[0].0 == "items"
    {
        return o[0].1.clone();
    }
    v
}

#[test]
fn every_pair_of_formats_converts() {
    for from in ALL {
        let (src, _) = convert::write(&fixture(), from, "  ");
        for to in ALL {
            let (out, _notes) = convert::convert(&src, from, to, "  ").unwrap_or_else(|e| panic!("{} -> {}: {e}", from.name(), to.name()));
            // The output parses in its own format and still has both records' names.
            let v = convert::parse(&out, to).unwrap_or_else(|e| panic!("{} -> {}: output does not parse: {e}\n{out}", from.name(), to.name()));
            let flat = format!("{v:?}");
            assert!(flat.contains("Ann") && flat.contains("Bo, Jr."), "{} -> {}: {out}", from.name(), to.name());
            // Precise and big numbers keep their digits.
            assert!(out.contains("12345678901234567890"), "{} -> {}: {out}", from.name(), to.name());
            assert!(out.contains("0.1"), "{} -> {}", from.name(), to.name());
        }
    }
}

#[test]
fn detect_source_format() {
    use lightpad::syntax::Lang;
    assert_eq!(convert::detect_source(Lang::Json, "{}"), Some(DataFormat::Json));
    assert_eq!(convert::detect_source(Lang::Plain, "{\"a\":1}"), Some(DataFormat::Json));
    assert_eq!(convert::detect_source(Lang::Plain, "<a/>"), Some(DataFormat::Xml));
    assert_eq!(convert::detect_source(Lang::Plain, "a,b\n1,2"), Some(DataFormat::Csv));
    assert_eq!(convert::detect_source(Lang::Plain, "a\tb\n1\t2"), Some(DataFormat::Tsv));
    assert_eq!(convert::detect_source(Lang::Plain, "[t]\na = 1"), Some(DataFormat::Toml));
    assert_eq!(convert::detect_source(Lang::Yaml, "a: 1"), Some(DataFormat::Yaml));
    for f in ALL {
        assert_eq!(DataFormat::from_lang(f.lang()), Some(f));
    }
    assert_eq!(convert::line_col("ab\ncd", 4), (2, 2));
}

#[test]
fn bom_and_crlf_input_is_accepted() {
    let v = convert::parse("\u{feff}a: 1\r\nb: 2\r\n", DataFormat::Yaml).unwrap();
    assert_eq!(v, obj(&[("a", n("1")), ("b", n("2"))]));
    let v = convert::parse("\u{feff}{\"a\":1}", DataFormat::Json).unwrap();
    assert_eq!(v, obj(&[("a", n("1"))]));
}

/// Tiny deterministic generator for fuzzing (no extra crates).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn readers_never_panic_on_truncated_or_random_input() {
    let samples: Vec<(DataFormat, String)> = ALL.iter().map(|&f| (f, convert::write(&fixture(), f, "  ").0)).collect();
    let alphabet: Vec<char> = "{}[]<>\"':,=-#&*!|>\\/\n\r\t ab01.e+x_?@%`~".chars().collect();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for (f, text) in &samples {
        let chars: Vec<char> = text.chars().collect();
        for cut in 0..chars.len() {
            let t: String = chars[..cut].iter().collect();
            let _ = convert::parse(&t, *f);
        }
        for _ in 0..400 {
            let mut c = chars.clone();
            for _ in 0..(rng.next() % 6 + 1) {
                let i = (rng.next() as usize) % c.len().max(1);
                let ch = alphabet[(rng.next() as usize) % alphabet.len()];
                if c.is_empty() || rng.next().is_multiple_of(2) {
                    c.insert(i.min(c.len()), ch);
                } else {
                    c[i] = ch;
                }
            }
            let t: String = c.into_iter().collect();
            for g in ALL {
                let _ = convert::parse(&t, g);
            }
        }
    }
    for _ in 0..2000 {
        let len = (rng.next() % 40) as usize;
        let t: String = (0..len).map(|_| alphabet[(rng.next() as usize) % alphabet.len()]).collect();
        for g in ALL {
            let _ = convert::parse(&t, g);
        }
    }
}
