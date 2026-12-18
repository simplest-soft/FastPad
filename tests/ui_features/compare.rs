//! Comparing tabs, files and selections.

use super::*;

#[test]
fn compare_two_tabs_side_by_side() {
    let t = TestApp::new();
    t.set_text("one\ntwo\nthree\nfour");
    t.exec(Command::NewTab);
    t.set_text("one\n2\nthree\nfour\nfive");
    t.with(|a| a.activate(0));
    testkit::expect(Prompt::Popup("Compare with Untitled 2".into()));
    t.key("Ctrl+D");
    t.wait_work(10);
    t.with(|a| {
        let c = a.compare.as_ref().expect("compare view");
        assert_eq!(c.diffs.len(), 2);
        let kinds: Vec<HunkKind> = c.rows.iter().map(|r| r.kind).collect();
        assert!(kinds.contains(&HunkKind::Modified));
        assert!(kinds.contains(&HunkKind::Added));
        a.render();
    });
    t.key("F8");
    t.with(|a| assert_eq!(a.compare.as_ref().unwrap().current, Some(1)));
    // Edit the source, refresh with F5.
    t.with(|a| {
        a.activate(1);
        a.doc_mut().editor.replace_all_undoable("one\ntwo\nthree\nfour");
        a.after_edit();
    });
    t.key("F5");
    t.wait_work(10);
    t.with(|a| assert!(a.compare.as_ref().unwrap().diffs.is_empty()));
    t.key("Escape");
    t.with(|a| assert!(a.compare.is_none()));
}

#[test]
fn compare_with_file_and_ignore_options() {
    let t = TestApp::new();
    let f = t.dir.join("other.txt");
    std::fs::write(&f, "Hello  World\nsame").unwrap();
    t.set_text("hello world\nsame");
    testkit::expect(Prompt::Popup("Compare with File...".into()));
    testkit::expect(Prompt::Open(vec![f]));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.with(|a| assert_eq!(a.compare.as_ref().unwrap().diffs.len(), 1));
    t.exec(Command::CompareIgnoreCase);
    t.wait_work(10);
    t.exec(Command::CompareIgnoreWs);
    t.wait_work(10);
    t.with(|a| {
        let c = a.compare.as_ref().unwrap();
        assert!(c.opts.ignore_case && c.opts.ignore_whitespace);
        assert!(c.diffs.is_empty());
    });
}

#[test]
fn compare_two_selections() {
    let t = TestApp::new();
    t.set_text("alpha beta\nalpha gamma");
    t.with(|a| {
        use lightpad::editor::Selection;
        a.doc_mut().editor.set_selections(vec![Selection::new(0, 10), Selection::new(11, 22)]);
    });
    testkit::expect(Prompt::Popup("Compare the Two Selections".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.with(|a| {
        let c = a.compare.as_mut().unwrap();
        assert_eq!(c.rows.len(), 1);
        assert_eq!(c.rows[0].kind, HunkKind::Modified);
        let (l, r) = c.char_ranges(0);
        assert!(!l.is_empty() && !r.is_empty());
    });
}
