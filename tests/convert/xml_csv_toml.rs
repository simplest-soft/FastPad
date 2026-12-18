//! XML, CSV/TSV and TOML readers and writers.

use super::*;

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
