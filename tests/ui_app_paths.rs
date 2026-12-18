//! Edge cases of commands, menu states and session restore: cancelled saves and closes, a
//! dirty reload declined, commands and menus with no document, crafted sessions (declined,
//! orphan snapshots), recovery data dropped and persistence errors.

use lightpad::platform::Answer;
use lightpad::session::{LoadedSession, PersistEvent, SessionData, TabMeta};
use lightpad::shortcuts::Command;
use lightpad::syntax::Lang;
use lightpad::testkit::{self, Prompt, TestApp};
use lightpad::ui::menu;

#[test]
fn save_all_stops_at_the_first_cancelled_save() {
    let t = TestApp::new();
    t.set_text("one");
    t.exec(Command::NewTab);
    t.set_text("two");
    // One Save dialog only: cancelling it stops Save All.
    testkit::expect(Prompt::Save(None));
    t.exec(Command::SaveAll);
    assert_eq!(testkit::pending(), 0);
    assert_eq!(testkit::save_suggestions().len(), 1);
}

#[test]
fn a_declined_reload_keeps_the_changes() {
    let t = TestApp::new();
    let p = t.dir.join("reload.txt");
    std::fs::write(&p, "on disk").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    t.set_text("edited");
    testkit::expect(Prompt::Message(Answer::No));
    t.exec(Command::Reload);
    assert_eq!(t.text(), "edited");
    // Closing the test app asks about the change.
    testkit::expect(Prompt::Message(Answer::No));
}

#[test]
fn close_others_skips_a_tab_whose_close_is_cancelled() {
    let t = TestApp::with_settings(Some(r#"{"restore_session": "never"}"#));
    t.set_text("keep (cancelled)");
    t.exec(Command::NewTab);
    t.set_text("discard");
    t.exec(Command::NewTab);
    t.set_text("active");
    testkit::expect(Prompt::Message(Answer::Cancel));
    testkit::expect(Prompt::Message(Answer::No));
    t.exec(Command::CloseOthers);
    assert_eq!(t.tab_count(), 2);
    assert_eq!(t.text(), "active");
    // Closing the test app asks about the two remaining changed tabs.
    testkit::expect(Prompt::Message(Answer::No));
    testkit::expect(Prompt::Message(Answer::No));
}

#[test]
fn an_edit_operation_that_changes_nothing_is_a_caret_move() {
    let t = TestApp::new();
    t.set_text("abc");
    t.set_caret(3);
    t.with(|a| {
        let v = a.doc().editor.version;
        a.edit_op(|e| e.set_caret(1));
        assert_eq!(a.doc().editor.version, v);
    });
    assert_eq!(t.caret(), 1);
}

#[test]
fn pasting_an_empty_clipboard_does_nothing() {
    let t = TestApp::new();
    t.set_text("abc");
    unsafe {
        use windows::Win32::System::DataExchange::*;
        // Another process (a parallel test run) may hold the clipboard for a moment.
        let mut tries = 0;
        while OpenClipboard(Some(t.hwnd)).is_err() {
            tries += 1;
            assert!(tries < 100, "the clipboard stayed busy");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        EmptyClipboard().unwrap();
        CloseClipboard().unwrap();
    }
    t.exec(Command::Paste);
    assert_eq!(t.text(), "abc");
}

#[test]
fn commands_and_menus_without_any_document() {
    let t = TestApp::new();
    t.with(|a| {
        while !a.ws.docs.is_empty() {
            a.ws.docs.remove(0);
        }
        // Menus asked while there is no document (between closing the last tab and the new one).
        assert!(!a.menu_checked(menu::lang_menu_id(Lang::Rust)));
        assert!(!a.menu_checked(Command::WordWrap.menu_id()));
        assert!(a.menu_enabled(Command::Save.menu_id()));
        // A command first opens a tab.
        a.exec(Command::SelectAll);
        assert_eq!(a.ws.docs.len(), 1);
    });
}

#[test]
fn compare_options_are_checked_in_the_menu() {
    let t = TestApp::new();
    t.set_text("a\nb\n");
    t.exec(Command::NewTab);
    t.set_text("a\nc\n");
    testkit::expect(Prompt::Popup("Compare with Untitled 1".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
    let checked = |t: &TestApp| t.with(|a| (a.menu_checked(Command::CompareIgnoreWs.menu_id()), a.menu_checked(Command::CompareIgnoreCase.menu_id())));
    let before = checked(&t);
    t.exec(Command::CompareIgnoreWs);
    t.exec(Command::CompareIgnoreCase);
    t.wait_work(10);
    let after = checked(&t);
    assert_eq!((!before.0, !before.1), after);
}

fn untitled_meta(doc_id: u64) -> TabMeta {
    TabMeta { doc_id, untitled: 1, ..Default::default() }
}

#[test]
fn asking_to_restore_an_empty_session_asks_nothing() {
    let t = TestApp::with_settings(Some(r#"{"restore_session": "ask"}"#));
    let n = t.tab_count();
    t.with(|a| a.restore_session(LoadedSession::default(), &[]));
    assert_eq!(testkit::pending(), 0);
    assert_eq!(t.tab_count(), n);
}

#[test]
fn a_declined_session_forgets_untitled_tabs_without_recovery_data() {
    let t = TestApp::with_settings(Some(r#"{"restore_session": "never"}"#));
    let closed = t.with(|a| a.ws.closed.len());
    let data = SessionData { tabs: vec![untitled_meta(500)], next_doc_id: 501, ..Default::default() };
    t.with(|a| a.restore_session(LoadedSession { data, ..Default::default() }, &[]));
    // Nothing to reopen: the empty untitled tab is not kept in the closed-tab history.
    t.with(|a| assert_eq!(a.ws.closed.len(), closed));
}

#[test]
fn orphan_snapshots_come_back_as_untitled_tabs() {
    let t = TestApp::new();
    let n = t.tab_count();
    let loaded = LoadedSession { orphans: vec![900], ..Default::default() };
    t.with(|a| a.restore_session(loaded, &[]));
    assert_eq!(t.tab_count(), n + 1);
    t.with(|a| {
        let d = a.ws.docs.iter().find(|d| d.id == 900).expect("the orphan's tab");
        assert!(d.path.is_none() && d.untitled >= 1);
        assert!(a.ws.next_doc_id > 900);
    });
}

#[test]
fn recovery_data_of_a_clean_document_is_dropped() {
    let t = TestApp::new();
    t.with(|a| {
        a.doc_mut().has_recovery = true;
        a.checkpoint_doc(0, true);
        assert!(!a.doc().has_recovery);
    });
}

#[test]
fn persistence_errors_are_shown_in_the_status_bar() {
    let t = TestApp::new();
    let (tx, rx) = std::sync::mpsc::channel();
    t.with(|a| a.persist.events = Some(rx));
    tx.send(PersistEvent::Error("The disk is full.".into())).unwrap();
    t.with(|a| {
        a.handle_persist_events();
        assert_eq!(a.status_msg, "The disk is full.");
    });
}
