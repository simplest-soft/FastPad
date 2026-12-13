mod common;

use common::Rng;
use lightpad::config::*;
use lightpad::diff::*;
use lightpad::search::*;
use lightpad::shortcuts::*;
use std::collections::BTreeMap;

// ---------- search ----------

fn s(q: &str, case: bool, word: bool, re: bool) -> Searcher {
    Searcher::new(&SearchOptions { query: q.into(), case_sensitive: case, whole_word: word, regex: re }).unwrap()
}

#[test]
fn plain_case_word() {
    let t = "Foo foo food (foo)";
    assert_eq!(s("foo", false, false, false).find_all(t).len(), 4);
    assert_eq!(s("foo", true, false, false).find_all(t).len(), 3);
    assert_eq!(s("foo", false, true, false).find_all(t), vec![0..3, 4..7, 14..17]);
    assert_eq!(s("(foo)", false, true, false).find_all(t), vec![13..18]);
    assert_eq!(s("a.b", false, false, false).find_all("a.b axb"), vec![0..3]);
}

#[test]
fn regex_multiline_crlf() {
    let t = "one\r\ntwo\r\nthree";
    assert_eq!(s("^t\\w+$", true, false, true).find_all(t), vec![5..8, 10..15]);
    assert_eq!(s("o\\r\\nt", true, false, true).find_all(t), vec![7..11]);
    assert_eq!(s("e.", true, false, true).find_all("e\r\n"), Vec::<std::ops::Range<usize>>::new());
}

#[test]
fn next_prev_wrap() {
    let t = "ab ab ab";
    let x = s("ab", true, false, false);
    assert_eq!(x.find_next(t, 1, false), Some(3..5));
    assert_eq!(x.find_next(t, 7, false), None);
    assert_eq!(x.find_next(t, 7, true), Some(0..2));
    assert_eq!(x.find_prev(t, 6, false), Some(3..5));
    assert_eq!(x.find_prev(t, 1, false), None);
    assert_eq!(x.find_prev(t, 1, true), Some(6..8));
    assert_eq!(x.find_next("é", 1, true), None);
    assert_eq!(x.find_all_limited(t, 2).len(), 2);
}

#[test]
fn replacement_templates() {
    let x = s(r"(\w+)=(?P<v>\d+)", true, false, true);
    let t = "a=1 b=22";
    let r = x.replace_all(t, r"${v}:$1\t\n$$\\\1\x");
    assert_eq!(r[0].1, "1:a\t\n$\\a\\x");
    assert_eq!(x.replacement(t, 4..8, "$2-$1"), "22-b");
    assert_eq!(x.replacement(t, 0..2, "$2"), "$2");
    assert_eq!(x.replace_all(t, "${missing}$9").len(), 2);
    let p = s("a", true, false, false);
    assert_eq!(p.replace_all("aa", r"x\ny\\z\q$1").len(), 2);
    assert_eq!(p.replacement("a", 0..1, r"x\ny\\z\q\t\r$1"), "x\ny\\z\\q\t\r$1");
    assert_eq!(expand(&x.regex().captures("k=5").unwrap(), "\\$ \\r$x"), "$ \r$x");
}

#[test]
fn friendly_errors() {
    let e = Searcher::new(&SearchOptions { query: "(abc".into(), regex: true, ..Default::default() }).unwrap_err();
    assert!(e.starts_with("Invalid regular expression: "), "{e}");
    assert!(!e.contains('\n'));
    assert_eq!(Searcher::new(&SearchOptions::default()).unwrap_err(), "Enter text to find.");
    let big = Searcher::new(&SearchOptions { query: "\\w{1000}{1000}".into(), regex: true, ..Default::default() }).unwrap_err();
    assert!(big.contains("too large") || big.starts_with("Invalid"), "{big}");
}

// ---------- diff ----------

fn lcs(a: &[u8], b: &[u8]) -> usize {
    let mut dp = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in 0..a.len() {
        for j in 0..b.len() {
            dp[i + 1][j + 1] = if a[i] == b[j] { dp[i][j] + 1 } else { dp[i][j + 1].max(dp[i + 1][j]) };
        }
    }
    dp[a.len()][b.len()]
}

#[test]
fn myers_is_minimal_random() {
    let mut rng = Rng(0xDEADBEEF);
    for _ in 0..500 {
        let n = rng.below(40) as usize;
        let m = rng.below(40) as usize;
        let alpha = 1 + rng.below(5) as u8;
        let a: Vec<u8> = (0..n).map(|_| rng.below(alpha as u64) as u8).collect();
        let b: Vec<u8> = (0..m).map(|_| rng.below(alpha as u64) as u8).collect();
        let ms = diff_slices(&a, &b);
        // Valid matches, increasing.
        let (mut pa, mut pb) = (0, 0);
        for mm in &ms {
            assert!(mm.a >= pa && mm.b >= pb);
            assert_eq!(&a[mm.a..mm.a + mm.len], &b[mm.b..mm.b + mm.len]);
            pa = mm.a + mm.len;
            pb = mm.b + mm.len;
        }
        assert_eq!(edit_distance(n, m, &ms), n + m - 2 * lcs(&a, &b), "{a:?} {b:?}");
    }
}

#[test]
fn heuristic_on_large_different_inputs_is_valid() {
    let mut rng = Rng(7);
    let a: Vec<u32> = (0..30_000).map(|_| rng.below(1000) as u32).collect();
    let b: Vec<u32> = (0..30_000).map(|_| rng.below(1000) as u32).collect();
    let ms = diff_slices(&a, &b);
    for mm in &ms {
        assert_eq!(&a[mm.a..mm.a + mm.len], &b[mm.b..mm.b + mm.len]);
    }
}

#[test]
fn line_hunks_and_options() {
    let a = ["one", "two", "three", "four"];
    let b = ["one", "TWO ", "three", "five", "six"];
    let h = diff_lines(&a, &b, DiffOptions::default());
    let kinds: Vec<HunkKind> = h.iter().map(|h| h.kind).collect();
    assert_eq!(kinds, vec![HunkKind::Equal, HunkKind::Modified, HunkKind::Equal, HunkKind::Modified]);
    let h = diff_lines(&a, &b, DiffOptions { ignore_case: true, ignore_whitespace: true });
    assert_eq!(h[0].kind, HunkKind::Equal);
    assert_eq!(h[0].a, 0..3);
    let h = diff_lines(&["a"], &["a", "b"], DiffOptions::default());
    assert_eq!(h[1].kind, HunkKind::Added);
    let h = diff_lines(&["a", "b"], &["b"], DiffOptions::default());
    assert_eq!(h[0].kind, HunkKind::Deleted);
    assert!(diff_lines(&[], &[], DiffOptions::default()).is_empty());
}

#[test]
fn char_level_diff() {
    let (ra, rb) = char_diff("hello world", "hello brave world", DiffOptions::default());
    assert!(ra.is_empty());
    assert_eq!(rb, vec![6..12]);
    let (ra, rb) = char_diff("Abc d", "abcd", DiffOptions { ignore_case: true, ignore_whitespace: true });
    assert!(ra.is_empty() && rb.is_empty());
    let (ra, _) = char_diff("abc", "xyz", DiffOptions::default());
    assert_eq!(ra, vec![0..3]);
}

// ---------- config ----------

#[test]
fn settings_parse_and_clamp() {
    let l = Settings::parse(
        r#"{
        // comment
        "theme": "dark", "font_size": 200, "tab_width": 0, "restore_session": "ask",
        "default_encoding": "utf-16 le bom", "default_line_ending": "lf", "renderer": "direct2d",
        "markdown_preview_width": 0.01, "formatters": {"python": "black -"}, "shortcuts": {"file.new": "Ctrl+Alt+N"},
        "closed_tab_history": 5, /* block */ "autosave_interval_ms": 1,
    }"#,
    );
    assert!(l.errors.is_empty(), "{:?}", l.errors);
    let s = l.settings;
    assert_eq!(s.theme, Theme::Dark);
    assert_eq!(s.font_size, 72.0);
    assert_eq!(s.tab_width, 1);
    assert_eq!(s.restore_session, RestoreMode::Ask);
    assert_eq!(s.default_encoding, lightpad::encoding::Encoding::Utf16LeBom);
    assert_eq!(s.renderer, Renderer::Direct2D);
    assert_eq!(s.markdown_preview_width, 0.15);
    assert_eq!(s.autosave_interval_ms, 200);
    assert_eq!(s.formatters["python"], "black -");
}

#[test]
fn settings_errors_are_reported() {
    let l = Settings::parse(r#"{"theme": "pink", "font_size": "big", "nope": 1, "word_wrap": true}"#);
    // Unknown keys ("nope") are ignored, not reported.
    assert_eq!(l.errors.len(), 2, "{:?}", l.errors);
    assert!(l.errors.iter().all(|e| !e.contains("nope")), "{:?}", l.errors);
    assert!(l.settings.word_wrap);
    assert_eq!(l.settings.theme, Theme::System);
    let l = Settings::parse("{ broken");
    assert!(l.errors[0].contains("line 1"), "{:?}", l.errors);
    let l = Settings::parse("[1]");
    assert_eq!(l.errors.len(), 1);
    let l = Settings::parse("   ");
    assert!(l.errors.is_empty());
    for (k, v) in [("restore_session", "\"x\""), ("renderer", "\"x\""), ("default_encoding", "\"x\""), ("default_line_ending", "\"x\""), ("font_family", "\"\"")] {
        let l = Settings::parse(&format!("{{\"{k}\": {v}}}"));
        assert_eq!(l.errors.len(), 1, "{k}");
    }
    let defaults = Settings::parse(&default_settings_text());
    assert!(defaults.errors.is_empty(), "{:?}", defaults.errors);
    assert_eq!(defaults.settings, Settings::default());
}

#[test]
fn settings_load_from_file() {
    let d = common::TempDir::new("cfg");
    assert!(Settings::load(&d.join("missing.json")).errors.is_empty());
    std::fs::write(d.join("s.json"), r#"{"tab_width": 8}"#).unwrap();
    assert_eq!(Settings::load(&d.join("s.json")).settings.tab_width, 8);
    assert!(!Settings::load(d.path()).errors.is_empty());
    assert_eq!(strip_json_comments(r#"{"a": "x//y", "b": [1,2,],}"#), r#"{"a": "x//y", "b": [1,2 ] }"#);
}

// ---------- shortcuts ----------

#[test]
fn chord_parse_display() {
    let k = KeyChord::parse("ctrl+shift+t").unwrap();
    assert_eq!(k.display(), "Ctrl+Shift+T");
    assert_eq!(KeyChord::parse("Ctrl++").unwrap().vk, 0xBB);
    assert_eq!(KeyChord::parse("Ctrl+=").unwrap().display(), "Ctrl+=");
    assert_eq!(KeyChord::parse("F12").unwrap().display(), "F12");
    assert_eq!(KeyChord::parse("Alt+PgDn").unwrap().display(), "Alt+PageDown");
    assert!(KeyChord::parse("Hyper+X").is_none());
    assert!(KeyChord::parse("Ctrl+Nope").is_none());
    assert!(KeyChord::parse("").is_none());
    assert_eq!(vk_name(0xFF), "VKFF");
}

#[test]
fn keymap_defaults_overrides_conflicts() {
    let (km, errs) = Keymap::build(&BTreeMap::new());
    assert!(errs.is_empty(), "{errs:?}");
    assert_eq!(km.lookup(KeyChord::parse("Ctrl+N").unwrap()), Some(Command::NewTab));
    assert_eq!(km.display_for(Command::ReopenClosed), "Ctrl+Shift+T");
    let mut o = BTreeMap::new();
    o.insert("file.new".to_string(), "Ctrl+Shift+T".to_string());
    o.insert("edit.copy".to_string(), "".to_string());
    o.insert("bogus".to_string(), "Ctrl+Q".to_string());
    o.insert("edit.cut".to_string(), "Nope+Q".to_string());
    let (km, errs) = Keymap::build(&o);
    assert_eq!(errs.len(), 2, "{errs:?}");
    assert_eq!(km.lookup(KeyChord::parse("Ctrl+Shift+T").unwrap()), Some(Command::NewTab));
    assert_eq!(km.chord_for(Command::ReopenClosed), None);
    assert_eq!(km.chord_for(Command::Copy), None);
    let mut o = BTreeMap::new();
    o.insert("file.new".to_string(), "Ctrl+Q".to_string());
    o.insert("file.open".to_string(), "Ctrl+Q".to_string());
    let (_, errs) = Keymap::build(&o);
    assert_eq!(errs.len(), 1);
    assert!(errs[0].contains("both"));
}

#[test]
fn command_ids_unique_and_menu_ids_round_trip() {
    let mut ids = std::collections::HashSet::new();
    for &c in Command::ALL {
        assert!(ids.insert(c.id()), "duplicate id {}", c.id());
        assert_eq!(Command::from_id(c.id()), Some(c));
        assert_eq!(Command::from_menu_id(c.menu_id()), Some(c));
        assert!(!c.plain_label().contains('&'));
    }
    assert_eq!(Command::from_menu_id(5), None);
    assert!(shortcuts_markdown().contains("| New | `file.new` | `Ctrl+N` |"));
}

#[test]
fn settings_text_helpers_edge_cases() {
    use serde_json::json;
    assert_eq!(Settings::parse(r#"{"theme": "light"}"#).settings.theme, Theme::Light);
    // Escapes and comment markers inside strings survive comment stripping.
    let s = strip_json_comments("{\"a\": \"x\\\"//y\", // c\n \"b\": 1,}");
    let v: serde_json::Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["a"], "x\"//y");
    // set_key: skips block comments, replaces values of every shape, keeps what follows.
    let t = "{ /* \"theme\": 1 */ \"theme\": \"d\\\"ark\", \"x\": 1 }";
    assert_eq!(set_key(t, "theme", &json!("light")), "{ /* \"theme\": 1 */ \"theme\": \"light\", \"x\": 1 }");
    assert_eq!(set_key("{\"x\": 1}", "x", &json!(2)), "{\"x\": 2}");
    assert_eq!(set_key("{\"x\": 1 // one\n}", "x", &json!(2)), "{\"x\": 2 // one\n}");
    assert_eq!(set_key("{\"x\": 1   \n}", "x", &json!(2)), "{\"x\": 2   \n}");
    assert_eq!(set_key("{\"x\": [1, {\"y\": 2}], \"z\": 0}", "x", &json!(3)), "{\"x\": 3, \"z\": 0}");
    assert_eq!(set_key("{\"x\": 1", "x", &json!(2)), "{\"x\": 2");
}

#[test]
fn diff_options_and_huge_lines() {
    let o = DiffOptions { ignore_whitespace: true, ignore_case: false };
    assert!(diff_lines(&["a b", "X"], &["ab", "x"], o).iter().any(|h| h.kind != HunkKind::Equal && h.a == (1..2)));
    assert!(diff_lines(&["a b"], &["ab"], o).iter().all(|h| h.kind == HunkKind::Equal));
    // Very long, different lines are reported as wholly changed without a char diff.
    let a = "a".repeat(8000);
    let b = "b".repeat(8000);
    assert_eq!(char_diff(&a, &b, DiffOptions::default()), (std::iter::once(0..8000).collect(), std::iter::once(0..8000).collect()));
}

#[test]
fn renderer_auto_means_the_default() {
    let l = Settings::parse(r#"{"renderer": "auto"}"#);
    assert!(l.errors.is_empty(), "{:?}", l.errors);
    assert_eq!(l.settings.renderer, Settings::default().renderer);
    let l = Settings::parse(r#"{"renderer": "fast"}"#);
    assert!(l.errors[0].contains("\"auto\""), "{:?}", l.errors);
}

#[test]
fn shortcut_editing_logic() {
    let k = |s: &str| KeyChord::parse(s).unwrap();
    let none = BTreeMap::new();
    // A new chord for a command; equal to the default drops the override.
    let (o, taken) = assign(&none, Command::DuplicateLine, Some(k("Ctrl+Alt+D")));
    assert_eq!(o.get("edit.duplicate_line").map(String::as_str), Some("Ctrl+Alt+D"));
    assert_eq!(taken, None);
    let (o2, _) = assign(&o, Command::DuplicateLine, Some(k("Ctrl+Shift+D")));
    assert!(o2.is_empty());
    // Taking the chord of another command removes that command's shortcut.
    let (o, taken) = assign(&none, Command::DuplicateLine, Some(k("Ctrl+N")));
    assert_eq!(taken, Some(Command::NewTab));
    assert_eq!(o.get("file.new").map(String::as_str), Some(""));
    let (km, errs) = Keymap::build(&o);
    assert!(errs.is_empty(), "{errs:?}");
    assert_eq!(km.lookup(k("Ctrl+N")), Some(Command::DuplicateLine));
    assert!(km.is_changed(Command::NewTab) && km.is_changed(Command::DuplicateLine));
    assert!(!km.is_changed(Command::Open));
    // Re-assigning a command back to its own chord takes nothing.
    let (_, taken) = assign(&none, Command::NewTab, Some(k("Ctrl+N")));
    assert_eq!(taken, None);
    // Removing: "" for a command with a default, nothing for one without.
    let (o, _) = assign(&none, Command::Copy, None);
    assert_eq!(o.get("edit.copy").map(String::as_str), Some(""));
    let (o, _) = assign(&none, Command::Reload, None);
    assert!(o.is_empty());
    // Reset brings the default back and takes it from whoever had it.
    let (o, _) = assign(&none, Command::Open, Some(k("Ctrl+N")));
    let (o, taken) = reset(&o, Command::NewTab);
    assert_eq!(taken, Some(Command::Open));
    let (km, errs) = Keymap::build(&o);
    assert!(errs.is_empty(), "{errs:?}");
    assert_eq!(km.lookup(k("Ctrl+N")), Some(Command::NewTab));
    assert_eq!(km.chord_for(Command::Open), None);
    let (o, taken) = reset(&none, Command::Reload);
    assert!(o.is_empty() && taken.is_none());
}

#[test]
fn which_keys_can_be_shortcuts() {
    let k = |s: &str| KeyChord::parse(s).unwrap();
    assert!(unusable_reason(k("Ctrl+K")).is_none());
    assert!(unusable_reason(k("Alt+K")).is_none());
    assert!(unusable_reason(k("F7")).is_none());
    assert!(unusable_reason(k("Shift+F7")).is_none());
    assert!(unusable_reason(k("K")).unwrap().contains("Ctrl or Alt"));
    assert!(unusable_reason(k("Shift+Delete")).is_some());
    assert!(unusable_reason(KeyChord::new(true, false, false, 0xFF)).unwrap().contains("cannot be used"));
    // Numeric keypad names round-trip.
    for vk in 0x60..=0x69u16 {
        let c = KeyChord::new(true, false, false, vk);
        assert_eq!(KeyChord::parse(&c.display()), Some(c));
    }
    assert_eq!(k("Ctrl+Num7").vk, 0x67);
    assert_eq!(k("Ctrl+NumDivide").vk, 0x6F);
    assert!(KeyChord::parse("Ctrl+Num12").is_none());
}

#[test]
fn objects_are_written_one_entry_per_line() {
    use serde_json::json;
    let out = set_key("{\n    \"theme\": \"dark\"\n}\n", "shortcuts", &json!({"file.new": "Ctrl+Alt+N", "edit.copy": ""}));
    assert_eq!(out, "{\n    \"theme\": \"dark\",\n    \"shortcuts\": {\n        \"edit.copy\": \"\",\n        \"file.new\": \"Ctrl+Alt+N\"\n    }\n}\n");
    let back = Settings::parse(&out);
    assert!(back.errors.is_empty(), "{:?}", back.errors);
    assert_eq!(back.settings.shortcuts["file.new"], "Ctrl+Alt+N");
    // Replacing it, and an empty object.
    assert_eq!(set_key(&out, "shortcuts", &json!({})), "{\n    \"theme\": \"dark\",\n    \"shortcuts\": {}\n}\n");
}

#[test]
fn unknown_settings_are_found_for_underlining() {
    use lightpad::config::unknown_keys;
    let text = "{\n  // \"commented\": 1,\n  \"theme\": \"dark\",\n  \"nope\": {\"inner\": 1},\n  /* \"x\": 2 */\n  \"shortcuts\": {\"also.inner\": \"Ctrl+K\"},\n  \"caf\\u00e9\" : [1, \"str: no\"],\n}\n";
    let found = unknown_keys(text);
    let names: Vec<&str> = found.iter().map(|k| k.2.as_str()).collect();
    assert_eq!(names, vec!["nope", "caf\u{e9}"]);
    // Byte ranges cover the quoted key.
    assert_eq!(&text[found[0].0..found[0].1], "\"nope\"");
    assert_eq!(&text[found[1].0..found[1].1], "\"caf\\u00e9\"");
    assert!(unknown_keys(&default_settings_text()).is_empty());
    assert!(unknown_keys("").is_empty());
    // Unterminated input does not panic.
    assert!(unknown_keys("{\"open").is_empty());
    assert!(unknown_keys("{/* never closed").is_empty());
    // A key that is not valid JSON is still named.
    assert_eq!(unknown_keys("{\"bad\\q\": 1}")[0].2, "bad\\q");
    let l = Settings::parse(text);
    assert!(l.errors.is_empty(), "{:?}", l.errors);
    assert_eq!(l.settings.theme, Theme::Dark);
}
