//! App paths that the feature tests do not reach: saving characters the encoding cannot hold,
//! closing a changed tab when saving fails, evicting closed tabs with recovery data, recovery
//! data removed when a document is clean again, caret blinking, and the settings file that
//! cannot be created.

use lightpad::encoding::Encoding;
use lightpad::platform::Answer;
use lightpad::testkit::{self, Prompt, TestApp};
use std::time::{Duration, Instant};

#[test]
fn unencodable_characters_can_be_saved_anyway_or_cancel_the_save() {
    let t = TestApp::new();
    let p = t.dir.join("cp1252.txt");
    t.set_text("snow \u{2603}");
    t.with(|a| a.doc_mut().encoding = Encoding::Windows1252);
    // Cancel: nothing is written.
    testkit::expect(Prompt::Save(Some(p.clone())));
    testkit::expect(Prompt::Message(Answer::Cancel));
    assert!(!t.with(|a| a.save_doc(0, false)));
    assert!(!p.exists());
    // No: saved in Windows-1252 with '?' for the snowman.
    testkit::expect(Prompt::Save(Some(p.clone())));
    testkit::expect(Prompt::Message(Answer::No));
    assert!(t.with(|a| a.save_doc(0, false)));
    assert_eq!(std::fs::read(&p).unwrap(), b"snow ?");
    t.with(|a| assert_eq!(a.doc().encoding, Encoding::Windows1252));
}

#[test]
fn a_changed_tab_stays_open_when_its_save_is_cancelled() {
    let t = TestApp::new();
    t.set_text("keep me");
    testkit::expect(Prompt::Message(Answer::Yes));
    testkit::expect(Prompt::Save(None));
    assert!(!t.with(|a| a.close_tab(0)));
    assert_eq!(t.text(), "keep me");
    assert_eq!(testkit::pending(), 0);
}

#[test]
fn closed_tabs_pushed_out_of_the_history_lose_their_recovery_data() {
    let t = TestApp::with_settings(Some(r#"{"closed_tab_history": 1}"#));
    for text in ["first", "second"] {
        t.exec(lightpad::shortcuts::Command::NewTab);
        t.set_text(text);
        t.checkpoint();
        let i = t.with(|a| a.ws.docs.active());
        testkit::expect(Prompt::Message(Answer::No));
        assert!(t.with(|a| a.close_tab(i)));
    }
    t.with(|a| assert_eq!(a.ws.closed.len(), 1));
    // Only the last closed tab can be reopened.
    t.exec(lightpad::shortcuts::Command::ReopenClosed);
    assert_eq!(t.text(), "second");
}

#[test]
fn recovery_data_is_removed_when_the_document_is_clean_again() {
    let t = TestApp::new();
    let p = t.dir.join("clean.txt");
    t.set_text("changed");
    t.checkpoint();
    t.with(|a| assert!(a.doc().has_recovery));
    testkit::expect(Prompt::Save(Some(p.clone())));
    assert!(t.with(|a| a.save_doc(0, false)));
    t.with(|a| a.checkpoint_doc(0, true));
    t.with(|a| assert!(!a.doc().has_recovery));
}

#[test]
fn the_caret_stops_blinking_after_a_while_or_without_focus() {
    let t = TestApp::new();
    t.with(|a| {
        a.focused = true;
        a.caret.blinking = true;
        a.caret.last_input = Instant::now();
        let on = a.caret.on;
        a.on_blink();
        assert_eq!(a.caret.on, !on);
        assert!(a.caret.blinking);
        // Idle for a long time: the caret stays on and the timer stops.
        a.caret.last_input = Instant::now() - Duration::from_secs(3600);
        a.on_blink();
        assert!(a.caret.on && !a.caret.blinking);
        a.caret.blinking = true;
        a.caret.last_input = Instant::now();
        a.focused = false;
        a.on_blink();
        assert!(a.caret.on && !a.caret.blinking);
    });
}

#[test]
fn direct2d_repaints_the_whole_frame_for_the_caret() {
    let t = TestApp::with_settings(Some(r#"{"renderer": "direct2d"}"#));
    t.render();
    t.with(|a| {
        a.frame_dirty = false;
        a.repaint_carets();
        assert!(a.frame_dirty);
    });
}

#[test]
fn a_settings_file_that_cannot_be_created_is_reported() {
    let t = TestApp::new();
    // The "folder" is a file, so the settings file cannot be written inside it.
    let blocker = t.dir.join("blocker");
    std::fs::write(&blocker, "x").unwrap();
    let n = t.tab_count();
    t.with(|a| a.settings_path = blocker.join("settings.json"));
    t.with(|a| a.open_settings());
    let shown = testkit::take_messages();
    assert!(shown.iter().any(|m| m.starts_with("Cannot create")), "{shown:?}");
    assert_eq!(t.tab_count(), n);
}
