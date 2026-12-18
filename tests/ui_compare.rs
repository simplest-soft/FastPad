//! UI tests of the compare view's less common paths: the compare menu's file choices and their
//! errors, selections on both sides, navigation edge cases, stale results, refresh of closed
//! documents. (The main flows are in ui_features.rs.)

use lightpad::app::compare::{Row, rows_from_hunks};
use lightpad::diff::{Hunk, HunkKind};
use lightpad::editor::Selection;
use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};

fn status(t: &TestApp) -> String {
    t.with(|a| a.status_msg.clone())
}

/// Two untitled tabs with these texts; the first is active.
fn two_tabs(left: &str, right: &str) -> TestApp {
    let t = TestApp::new();
    t.set_text(left);
    t.exec(Command::NewTab);
    t.set_text(right);
    t.with(|a| a.activate(0));
    t
}

fn compare_with_tab_2(t: &TestApp) {
    testkit::expect(Prompt::Popup("Compare with Untitled 2".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
}

#[test]
fn dismissing_the_compare_menu_does_nothing() {
    let t = TestApp::new();
    testkit::expect(Prompt::Popup(String::new()));
    t.exec(Command::Compare);
    t.with(|a| assert!(a.compare.is_none()));
    assert_eq!(testkit::pending(), 0);
}

#[test]
fn compare_with_a_file_that_cannot_be_read_reports_it() {
    let t = TestApp::new();
    let missing = t.dir.join("missing.txt");
    testkit::expect(Prompt::Popup("Compare with File...".into()));
    testkit::expect(Prompt::Open(vec![missing]));
    testkit::expect(Prompt::Message(lightpad::platform::Answer::Ok));
    t.exec(Command::Compare);
    t.with(|a| assert!(a.compare.is_none()));
    let msgs = testkit::take_messages();
    assert!(msgs.iter().any(|m| m.contains("Cannot open") && m.contains("missing.txt")), "{msgs:?}");
    // Cancelling the file dialog does nothing.
    testkit::expect(Prompt::Popup("Compare with File...".into()));
    testkit::expect(Prompt::Open(vec![]));
    t.exec(Command::Compare);
    t.with(|a| assert!(a.compare.is_none()));
}

#[test]
fn compare_two_files() {
    let t = TestApp::new();
    let (a, b) = (t.dir.join("a.txt"), t.dir.join("b.txt"));
    std::fs::write(&a, "one\ntwo\n").unwrap();
    std::fs::write(&b, "one\n2\n").unwrap();
    testkit::expect(Prompt::Popup("Compare Two Files...".into()));
    testkit::expect(Prompt::Open(vec![a.clone(), b.clone()]));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.with(|app| {
        let c = app.compare.as_ref().expect("compare view");
        assert_eq!((c.left.title.as_str(), c.right.title.as_str()), ("a.txt", "b.txt"));
        assert_eq!(c.diffs.len(), 1);
    });
}

#[test]
fn compare_two_files_needs_exactly_two_readable_files() {
    let t = TestApp::new();
    let a = t.dir.join("a.txt");
    std::fs::write(&a, "x").unwrap();
    // One file.
    testkit::expect(Prompt::Popup("Compare Two Files...".into()));
    testkit::expect(Prompt::Open(vec![a.clone()]));
    testkit::expect(Prompt::Message(lightpad::platform::Answer::Ok));
    t.exec(Command::Compare);
    assert!(testkit::take_messages().iter().any(|m| m.contains("exactly two")));
    // One of the two cannot be read.
    testkit::expect(Prompt::Popup("Compare Two Files...".into()));
    testkit::expect(Prompt::Open(vec![a.clone(), t.dir.join("gone.txt")]));
    testkit::expect(Prompt::Message(lightpad::platform::Answer::Ok));
    t.exec(Command::Compare);
    assert!(testkit::take_messages().iter().any(|m| m.contains("gone.txt")));
    // Cancelled.
    testkit::expect(Prompt::Popup("Compare Two Files...".into()));
    testkit::expect(Prompt::Open(vec![]));
    t.exec(Command::Compare);
    t.with(|app| assert!(app.compare.is_none()));
    assert!(testkit::take_messages().is_empty());
}

#[test]
fn selections_in_both_tabs_compare_the_selections() {
    let t = two_tabs("keep LEFT keep", "keep RIGHT keep");
    for i in [0, 1] {
        t.with(|a| {
            a.activate(i);
            a.doc_mut().editor.set_selections(vec![Selection::new(5, 9 + i)]);
        });
    }
    t.with(|a| a.activate(0));
    compare_with_tab_2(&t);
    t.with(|a| {
        let c = a.compare.as_ref().unwrap();
        assert_eq!(c.left.title, "Untitled 1 (selection)");
        assert_eq!((c.left.text.as_str(), c.right.text.as_str()), ("LEFT", "RIGHT"));
        assert_eq!((c.left.range.clone(), c.right.range.clone()), (Some(5..9), Some(5..10)));
    });
    // Refresh re-reads the selected ranges from the documents.
    t.with(|a| {
        a.activate(1);
        a.doc_mut().editor.replace_all_undoable("keep LEFT keep");
        a.after_edit();
    });
    t.key("F5");
    t.wait_work(10);
    t.with(|a| assert_eq!(a.compare.as_ref().unwrap().right.text, "LEFT "));
}

#[test]
fn next_difference_of_identical_documents_does_nothing() {
    let t = two_tabs("same", "same");
    compare_with_tab_2(&t);
    t.key("F8");
    t.with(|a| assert_eq!(a.compare.as_ref().unwrap().current, None));
    assert!(status(&t).contains("identical"), "{}", status(&t));
}

#[test]
fn previous_difference_from_none_goes_to_the_last() {
    // An index out of range is ignored.
    let t = two_tabs("a\nb\nc\nd\ne", "A\nb\nC\nd\nE");
    compare_with_tab_2(&t);
    t.with(|a| {
        a.compare.as_mut().unwrap().current = None;
        a.compare_nav(false);
        assert_eq!(a.compare.as_ref().unwrap().current, Some(2));
        a.compare_goto(99);
        assert_eq!(a.compare.as_ref().unwrap().current, Some(2));
    });
}

#[test]
fn a_result_for_an_older_comparison_is_ignored() {
    let t = two_tabs("one", "two");
    compare_with_tab_2(&t);
    // Comparing again while a comparison is open keeps its options and bumps its generation.
    t.exec(Command::CompareIgnoreCase);
    t.wait_work(10);
    compare_with_tab_2(&t);
    t.with(|a| {
        let c = a.compare.as_ref().unwrap();
        assert!(c.opts.ignore_case);
        let (old_gen, rows) = (c.gen_ - 1, c.rows.len());
        a.apply_diff(old_gen, vec![], vec!["x".into()], vec!["y".into()], 1.0);
        assert_eq!(a.compare.as_ref().unwrap().rows.len(), rows);
    });
}

#[test]
fn refresh_reads_files_of_closed_tabs_again() {
    let t = TestApp::new();
    let (a, b) = (t.dir.join("a.txt"), t.dir.join("b.txt"));
    std::fs::write(&a, "one\n").unwrap();
    std::fs::write(&b, "two\n").unwrap();
    t.with(|app| app.open_paths(&[a.clone(), b.clone()]));
    t.with(|app| app.activate(0));
    testkit::expect(Prompt::Popup("Compare with b.txt".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
    // Close both tabs: the comparison stays, and refresh reads the files from disk.
    t.with(|app| {
        let ids: Vec<u64> = app.ws.docs.iter().map(|d| d.id).collect();
        assert!(ids.iter().all(|&id| app.compare.as_ref().unwrap().involves(id)));
        app.close_tab(1);
        app.close_tab(0);
    });
    std::fs::write(&a, "ONE\n").unwrap();
    std::fs::write(&b, "TWO\n").unwrap();
    t.with(|app| app.compare_refresh());
    t.wait_work(10);
    t.with(|app| {
        let c = app.compare.as_ref().unwrap();
        assert_eq!((c.left.text.as_str(), c.right.text.as_str()), ("ONE\n", "TWO\n"));
        assert!(!c.involves(u64::MAX));
    });
}

#[test]
fn rows_and_descriptions_of_deleted_lines() {
    let hunks = [Hunk { kind: HunkKind::Equal, a: 0..1, b: 0..1 }, Hunk { kind: HunkKind::Deleted, a: 1..3, b: 1..1 }];
    let (rows, diffs) = rows_from_hunks(&hunks);
    assert_eq!(diffs, vec![1]);
    assert_eq!(rows[1..], [Row { l: Some(1), r: None, kind: HunkKind::Deleted }, Row { l: Some(2), r: None, kind: HunkKind::Deleted }]);

    let t = two_tabs("keep\ngone 1\ngone 2", "keep");
    compare_with_tab_2(&t);
    t.with(|a| {
        let c = a.compare.as_mut().unwrap();
        assert_eq!(c.describe_diff(0), "Deleted: left lines 2 to 3");
        // Rows that are not modified have no intra-line differences.
        assert_eq!(c.char_ranges(0), (vec![], vec![]));
    });
}
