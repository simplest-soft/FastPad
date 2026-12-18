//! Across formats: round trips, every pair, detection, BOM/CRLF input and fuzzing.

use super::*;

const ALL: [DataFormat; 6] = [DataFormat::Json, DataFormat::Yaml, DataFormat::Xml, DataFormat::Csv, DataFormat::Tsv, DataFormat::Toml];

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

fn toml_items(v: Value) -> Value {
    if let Value::Obj(o) = &v
        && o.len() == 1
        && o[0].0 == "items"
    {
        return o[0].1.clone();
    }
    v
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
