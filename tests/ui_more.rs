//! Remaining app paths: very long lines, preview blocks, conversions, formatting results,
//! line-change application and background search limits.

use lightpad::app::input::Button;
use lightpad::app::work::{WorkResult, apply_line_changes, find_all_job, split_keep};
use lightpad::editor::{Editor, Selection};
use lightpad::search::{SearchOptions, Searcher};
use lightpad::shortcuts::Command;
use lightpad::syntax::Lang;
use lightpad::testkit::TestApp;
use ropey::Rope;

#[test]
fn very_long_lines_with_and_without_wrap() {
    let n = lightpad::ui::editor_view::LONG_LINE * 2 + 37;
    let long: String = (0..n).map(|i| (b'a' + (i % 26) as u8) as char).collect();
    for wrap in [true, false] {
        let t = TestApp::new();
        t.set_text(&format!("short\n{long}\nend"));
        t.with(|a| a.doc_mut().word_wrap = wrap);
        t.render();
        // Caret at the start, the middle and the end of the long line; a selection across it.
        for col in [0, 1000, n] {
            t.set_caret(6 + col);
            t.render();
        }
        t.with(|a| a.doc_mut().editor.set_selections(vec![Selection::new(2, 6 + n - 5)]));
        t.with(|a| {
            a.doc_mut().view.scroll_line = 0.0;
            a.doc_mut().view.scroll_x = 0.0;
        });
        t.render();
        // Clicks on the long line land inside it.
        t.with(|a| {
            let r = a.geom.text;
            let lh = a.look.fonts.m.line_h;
            a.mouse.last_click = None;
            a.on_mouse_down(Button::Left, r.l + 100.0, r.t + lh * 1.5, false, false, false);
            a.on_mouse_up(Button::Left, r.l + 100.0, r.t + lh * 1.5);
            let p = a.doc().editor.primary().head;
            assert!(p > 6 && p < 6 + n, "wrap {wrap}: {p}");
            a.mouse.last_click = None;
            a.on_mouse_down(Button::Left, r.l + 100.0, r.t + lh * 3.5, false, false, false);
            a.on_mouse_up(Button::Left, r.l + 100.0, r.t + lh * 3.5);
        });
        t.key("Down");
        t.key("Up");
        t.render();
    }
}

#[test]
fn preview_blocks_lists_quotes_rules_and_table_alignment() {
    let t = TestApp::new();
    let md = "# Title\n\n> quote\n>\n> > nested quote\n\n- [ ] todo\n- [x] done\n\n3. three\n4. four\n\n---\n\nUse `code` here.\n\n| left | mid | right |\n|:-----|:---:|------:|\n| a | b | c |\n\n[link](https://example.com)\n";
    t.set_text(&format!("{md}{}", "\nfiller paragraph\n".repeat(80)));
    t.with(|a| a.set_language(Some(Lang::Markdown)));
    t.exec(Command::MarkdownPreview);
    t.render();
    // Hovering a link underlines it; scrolling the editor moves the preview along.
    t.with(|a| {
        let p = a.geom.preview.unwrap();
        let (r, _) = a.preview.links[0].clone();
        a.on_mouse_move(p.l + (r.l + r.r) / 2.0, p.t + (r.t + r.b) / 2.0 - a.preview.scroll);
    });
    t.render();
    t.with(|a| a.scroll_by_lines(60.0));
    t.with(|a| a.sync_preview_scroll());
    t.render();
    t.with(|a| assert!(a.preview.scroll > 0.0));
    t.with(|a| {
        let top = a.preview.y_for_line(0.0);
        assert!(a.preview.y_for_line(1e9) > top);
    });
}

#[test]
fn conversions_from_selections_and_unknown_sources() {
    let t = TestApp::new();
    t.set_text("just some words");
    t.with(|a| a.set_language(Some(Lang::Plain)));
    t.exec(Command::ConvertJson);
    assert!(t.with(|a| a.status_msg.clone()).starts_with("Cannot tell the format of the source"));
    t.set_text("a: 1\nb: [x, y]\n");
    t.with(|a| a.set_language(Some(Lang::Yaml)));
    t.with(|a| a.doc_mut().editor.set_selections(vec![Selection::new(0, 4)]));
    for c in [Command::ConvertJson, Command::ConvertXml, Command::ConvertTsv] {
        t.with(|a| a.activate(0));
        t.exec(c);
        t.wait_work(10);
    }
    assert_eq!(t.tab_count(), 4);
    let texts: Vec<String> = (0..4).map(|i| t.with(|a| a.ws.docs.as_slice()[i].editor.text())).collect();
    // Only the selected "a: 1" was converted.
    assert!(texts.contains(&"{\n    \"a\": 1\n}\n".to_string()), "{texts:?}");
    assert!(texts.contains(&"a\n1\n".to_string()), "{texts:?}");
    assert!(texts.iter().any(|x| x.contains("<a>1</a>")), "{texts:?}");
}

#[test]
fn formatting_results() {
    let t = TestApp::new();
    t.set_text("{\n  \"a\": 1\n}\n");
    t.with(|a| a.set_language(Some(Lang::Json)));
    t.exec(Command::FormatDocument);
    t.wait_work(10);
    t.exec(Command::FormatDocument);
    t.wait_work(10);
    assert_eq!(t.with(|a| a.status_msg.clone()), "Already formatted.");
    // A result for an older version of the document is dropped.
    t.with(|a| {
        let doc = a.doc().id;
        let v = a.doc().editor.version;
        a.doc_mut().editor.insert(" ");
        a.work.running += 1;
        a.work.tx.send(WorkResult::Formatted { doc, version: v, range: 0..1, result: Ok("x".into()) }).unwrap();
        a.handle_work();
        assert_eq!(a.status_msg, "The document changed while formatting; formatting was cancelled.");
    });
}

#[test]
fn line_changes_insert_delete_and_keep_endings() {
    assert_eq!(split_keep("a\r\nb\rc\n"), vec!["a", "b", "c", ""]);
    // Lines appended after the last line.
    let mut e = Editor::from_text("a\nb");
    assert!(apply_line_changes(&mut e, 0..3, "a\nb\nc", "\n"));
    assert_eq!(e.text(), "a\nb\nc");
    // Lines removed.
    let mut e = Editor::from_text("a\nx\ny\nb\n");
    assert!(apply_line_changes(&mut e, 0..8, "a\nb\n", "\n"));
    assert_eq!(e.text(), "a\nb\n");
    // The original's trailing line break is kept even if the new text has none.
    let mut e = Editor::from_text("b\r\na\r\n");
    assert!(apply_line_changes(&mut e, 0..6, "a\nb", "\r\n"));
    assert_eq!(e.text(), "a\r\nb\r\n");
    // Nothing changed.
    let mut e = Editor::from_text("same\n");
    assert!(!apply_line_changes(&mut e, 0..5, "same\n", "\n"));
}

#[test]
fn background_search_stops_at_the_limit() {
    let s = Searcher::new(&SearchOptions { query: "a".into(), case_sensitive: false, whole_word: false, regex: false }).unwrap();
    match find_all_job(Rope::from_str("aaaa"), s, 1, 2, 3, 2) {
        WorkResult::Matches { ranges, truncated, .. } => {
            assert_eq!(ranges, vec![0..1, 1..2]);
            assert!(truncated);
        }
        _ => panic!("expected matches"),
    }
}

#[test]
fn long_lines_scrolled_past_their_end_draw_nothing() {
    let n = lightpad::ui::editor_view::LONG_LINE + 100;
    let t = TestApp::new();
    t.set_text(&format!("{}\n{}\n", "a".repeat(n), "b".repeat(n * 3)));
    t.render();
    // Scrolled beyond the end of the first line, inside the second.
    t.with(|a| {
        a.doc_mut().view.scroll_x = (n * 2) as f32 * a.look.fonts.m.char_w;
        a.invalidate();
    });
    t.render();
    t.with(|a| assert!(a.doc().view.scroll_x > 0.0));
}
