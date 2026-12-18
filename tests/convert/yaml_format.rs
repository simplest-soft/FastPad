//! YAML: core schema scalars, blocks, flow, anchors, documents and quoting.

use super::*;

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
