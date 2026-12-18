//! Restoring the session after a restart or a crash, and the restore choices.

use super::*;

#[test]
fn session_restores_tabs_content_selection_and_view_exactly() {
    let t = TestApp::new();
    let fd = files_dir(&t.dir);
    let f = write(&fd, "notes.txt", "line one\nline two\nline three\n");
    t.with(|a| {
        a.open_path(&f, None);
    });
    t.with(|a| {
        a.doc_mut().editor.set_selections(vec![Selection::new(5, 8), Selection::caret(14)]);
        a.doc_mut().word_wrap = true;
    });
    t.exec(Command::NewTab);
    t.type_text("unsaved draft ✓");
    t.with(|a| a.set_language(Some(lightpad::syntax::Lang::Markdown)));
    t.exec(Command::NewTab);
    t.type_text("third");
    t.with(|a| a.activate(1));
    let dir = t.close();

    let t = TestApp::open_in(dir, &[]);
    assert_eq!(t.titles(), vec!["notes.txt", "Untitled 1", "Untitled 2"]);
    t.with(|a| {
        assert_eq!(a.ws.docs.active(), 1);
        assert_eq!(a.doc().editor.text(), "unsaved draft ✓");
        assert_eq!(a.doc().language.as_deref(), Some("markdown"));
        assert!(a.doc().is_dirty());
        // Inactive tabs load lazily.
        assert!(!a.ws.docs.as_slice()[0].loaded);
        assert!(!a.ws.docs.as_slice()[2].loaded);
        a.activate(0);
        let d = a.doc();
        assert!(d.loaded);
        assert_eq!(d.editor.text(), "line one\nline two\nline three\n");
        assert_eq!(d.editor.selections(), &[Selection::new(5, 8), Selection::caret(14)]);
        assert!(d.word_wrap);
        assert!(!d.is_dirty());
        a.activate(2);
        assert_eq!(a.doc().editor.text(), "third");
    });
}

#[test]
fn unsaved_changes_to_a_file_survive_restart() {
    let t = TestApp::new();
    let f = write(&files_dir(&t.dir), "a.txt", "original");
    t.with(|a| {
        a.open_path(&f, None);
        a.doc_mut().editor.set_caret(8);
    });
    t.type_text(" edited");
    let dir = t.close();
    // The file itself is untouched.
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "original");
    let t = TestApp::open_in(dir, &[]);
    t.with(|a| {
        assert_eq!(a.doc().editor.text(), "original edited");
        assert!(a.doc().is_dirty());
    });
    // Saving clears the recovery data.
    t.key("Ctrl+S");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "original edited");
    t.with(|a| assert!(!a.doc().is_dirty()));
}

#[test]
fn crash_recovers_checkpointed_work_and_reports_it() {
    let t = TestApp::new();
    t.type_text("first part");
    t.checkpoint();
    t.type_text(", second part");
    t.checkpoint();
    t.exec(Command::NewTab);
    t.type_text("other tab");
    t.checkpoint();
    let dir = t.crash();

    let t = TestApp::open_in(dir, &[]);
    t.with(|a| {
        assert!(a.persist.crashed_previously);
        assert!(a.status_msg.contains("did not close properly"), "{}", a.status_msg);
        assert_eq!(a.ws.docs.len(), 2);
        assert_eq!(a.doc().editor.text(), "other tab");
        a.activate(0);
        assert_eq!(a.doc().editor.text(), "first part, second part");
    });
}

#[test]
fn crash_recovery_replays_journal_over_snapshot() {
    let t = TestApp::new();
    // A big first snapshot, then many small journaled edits.
    let base = "x".repeat(50_000);
    t.with(|a| {
        a.doc_mut().editor.insert(&base);
        a.after_edit();
    });
    t.checkpoint();
    for k in 0..30 {
        t.type_text(&format!("{k},"));
        t.checkpoint();
    }
    t.key("Ctrl+Home");
    t.key("Delete");
    t.checkpoint();
    let expected = t.text();
    let dir = t.crash();
    let t = TestApp::open_in(dir, &[]);
    assert_eq!(t.text(), expected);
}

#[test]
fn reopen_closed_tab_brings_back_unsaved_content_even_after_restart() {
    let t = TestApp::new();
    t.type_text("keep me");
    t.exec(Command::NewTab);
    t.with(|a| a.activate(0));
    // Closing a tab with unsaved changes asks first; Cancel keeps it open.
    testkit::expect(Prompt::Message(Answer::Cancel));
    t.key("Ctrl+W");
    assert_eq!(t.tab_count(), 2);
    assert_eq!(testkit::pending(), 0);
    // Don't Save: the text still goes to the closed-tab history.
    testkit::expect(Prompt::Message(Answer::No));
    t.key("Ctrl+W");
    assert_eq!(t.tab_count(), 1);
    t.key("Ctrl+Shift+T");
    assert_eq!(t.tab_count(), 2);
    t.with(|a| assert_eq!(a.doc().editor.text(), "keep me"));
    // Close again, restart, reopen.
    testkit::expect(Prompt::Message(Answer::No));
    t.key("Ctrl+W");
    let dir = t.close();
    let t = TestApp::open_in(dir, &[]);
    assert_eq!(t.tab_count(), 1);
    t.key("Ctrl+Shift+T");
    t.with(|a| {
        assert_eq!(a.doc().editor.text(), "keep me");
        assert!(a.doc().is_dirty());
    });
}

#[test]
fn empty_untitled_tabs_are_not_remembered() {
    let t = TestApp::new();
    t.exec(Command::NewTab);
    t.key("Ctrl+W");
    t.with(|a| assert!(a.ws.closed.is_empty()));
}

#[test]
fn restore_never_moves_the_session_to_closed_history() {
    let t = TestApp::new();
    t.type_text("draft");
    let dir = t.close();
    std::fs::write(dir.join("settings.json"), r#"{ "restore_session": "never" }"#).unwrap();
    let t = TestApp::open_in(dir, &[]);
    assert_eq!(t.tab_count(), 1);
    assert_eq!(t.text(), "");
    t.key("Ctrl+Shift+T");
    assert_eq!(t.text(), "draft");
    // With restore off, closing asks about unsaved documents.
    testkit::expect(Prompt::Message(Answer::No));
    let _ = t.close();
}

#[test]
fn restore_ask_declined_keeps_tabs_reopenable() {
    let t = TestApp::new();
    t.type_text("draft");
    let dir = t.close();
    std::fs::write(dir.join("settings.json"), r#"{ "restore_session": "ask" }"#).unwrap();
    // open_in resets the queue, so answer through a pre-seeded settings run.
    let d2 = dir.clone();
    let t = {
        testkit::reset();
        lightpad::window::APP.with(|a| a.borrow_mut().take());
        // Queue the answer for the restore prompt before the session starts.
        let hwnd = lightpad::window::create_window(d2.clone(), false).unwrap();
        testkit::expect(Prompt::Message(Answer::No));
        lightpad::window::start_session(hwnd, &[]);
        assert_eq!(testkit::pending(), 0);
        let n = lightpad::window::with_app(|a| a.ws.docs.len()).unwrap();
        let text = lightpad::window::with_app(|a| a.doc().editor.text()).unwrap();
        lightpad::window::with_app(|a| a.shutdown());
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
        }
        lightpad::window::APP.with(|a| a.borrow_mut().take());
        (n, text)
    };
    assert_eq!(t, (1, String::new()));
    let _ = std::fs::remove_dir_all(&dir);
}
