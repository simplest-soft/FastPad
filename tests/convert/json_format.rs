//! JSON: order, numbers, JSONC, escapes and error positions.

use super::*;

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
