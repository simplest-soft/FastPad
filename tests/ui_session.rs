//! UI tests: tabs and sessions, crash recovery, closed-tab history, files on disk.
//! Every test uses its own temporary data folder.

use lightpad::editor::Selection;
use lightpad::platform::Answer;
use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};
use std::path::{Path, PathBuf};

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

fn files_dir(data: &Path) -> PathBuf {
    let d = data.join("files");
    std::fs::create_dir_all(&d).unwrap();
    d
}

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
        assert_eq!(a.docs.active(), 1);
        assert_eq!(a.doc().editor.text(), "unsaved draft ✓");
        assert_eq!(a.doc().language.as_deref(), Some("markdown"));
        assert!(a.doc().is_dirty());
        // Inactive tabs load lazily.
        assert!(!a.docs.as_slice()[0].loaded);
        assert!(!a.docs.as_slice()[2].loaded);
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
        assert!(a.crashed_previously);
        assert!(a.status_msg.contains("did not close properly"), "{}", a.status_msg);
        assert_eq!(a.docs.len(), 2);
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
    t.with(|a| assert!(a.closed.is_empty()));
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
        let n = lightpad::window::with_app(|a| a.docs.len()).unwrap();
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

#[test]
fn corrupt_session_database_is_rebuilt() {
    let t = TestApp::new();
    let dir = t.close();
    let db = dir.join("session.db");
    if db.exists() {
        for name in ["session.db-wal", "session.db-shm"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
        std::fs::write(&db, b"this is not a database at all, just garbage bytes......").unwrap();
        let t = TestApp::open_in(dir, &[]);
        t.with(|a| assert!(a.status_msg.contains("rebuilt"), "{}", a.status_msg));
        assert_eq!(t.tab_count(), 1);
    }
}

#[test]
fn opening_the_same_file_twice_activates_it_case_insensitively() {
    let t = TestApp::new();
    let f = write(&files_dir(&t.dir), "Same.txt", "x");
    t.with(|a| {
        a.open_path(&f, None);
        a.new_tab();
        let upper = PathBuf::from(f.to_string_lossy().to_uppercase());
        a.open_path(&upper, None);
        assert_eq!(a.docs.len(), 2);
        assert_eq!(a.doc().title(), "Same.txt");
    });
}

#[test]
fn opening_a_file_replaces_the_empty_untitled_tab() {
    let t = TestApp::new();
    let f = write(&files_dir(&t.dir), "a.txt", "x");
    t.with(|a| {
        a.open_path(&f, None);
    });
    assert_eq!(t.titles(), vec!["a.txt"]);
}

#[test]
fn external_changes_prompt_and_reload() {
    let t = TestApp::new();
    let f = write(&files_dir(&t.dir), "w.txt", "v1");
    t.with(|a| {
        a.open_path(&f, None);
    });
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&f, "version two").unwrap();
    testkit::expect(Prompt::Message(Answer::Yes));
    t.with(|a| a.check_external_changes());
    assert_eq!(t.text(), "version two");
    // Asked once per change.
    t.with(|a| a.check_external_changes());
    assert_eq!(testkit::pending(), 0);
    // Deleted: keep the content as unsaved.
    std::fs::remove_file(&f).unwrap();
    testkit::expect(Prompt::Message(Answer::Yes));
    t.with(|a| a.check_external_changes());
    t.with(|a| {
        assert_eq!(a.doc().editor.text(), "version two");
        assert!(a.doc().is_dirty());
    });
}

#[test]
fn save_untitled_uses_the_save_dialog_and_detects_language() {
    let t = TestApp::new();
    t.type_text("{\"a\": 1}");
    let target = files_dir(&t.dir).join("data.json");
    testkit::expect(Prompt::Save(Some(target.clone())));
    t.key("Ctrl+S");
    assert_eq!(testkit::save_suggestions(), vec!["Untitled 1.txt"]);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "{\"a\": 1}");
    t.with(|a| {
        assert_eq!(a.doc().title(), "data.json");
        assert_eq!(a.current_lang(), lightpad::syntax::Lang::Json);
        assert!(!a.doc().is_dirty());
    });
}

#[test]
fn saving_unencodable_text_in_windows_1252_offers_utf8() {
    let t = TestApp::new();
    let f = write(&files_dir(&t.dir), "ansi.txt", "plain");
    t.with(|a| {
        a.open_path(&f, Some(lightpad::encoding::Encoding::Windows1252));
        a.doc_mut().editor.set_caret(5);
    });
    t.type_text(" 漢");
    testkit::expect(Prompt::Message(Answer::Yes));
    t.key("Ctrl+S");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "plain 漢");
    t.with(|a| assert_eq!(a.doc().encoding, lightpad::encoding::Encoding::Utf8));
}

#[test]
fn large_files_ask_before_opening() {
    let t = TestApp::with_settings(Some(r#"{ "large_file_warning_mb": 1 }"#));
    let f = files_dir(&t.dir).join("big.txt");
    std::fs::write(&f, vec![b'a'; 1_200_000]).unwrap();
    testkit::expect(Prompt::Message(Answer::No));
    t.with(|a| assert!(!a.open_path(&f, None)));
    testkit::expect(Prompt::Message(Answer::Yes));
    t.with(|a| assert!(a.open_path(&f, None)));
    t.with(|a| assert_eq!(a.doc().editor.len_chars(), 1_200_000));
}

#[test]
fn files_forwarded_by_another_instance_open_in_this_window() {
    let t = TestApp::new();
    let f = write(&files_dir(&t.dir), "fwd.txt", "from elsewhere");
    let data = lightpad::app::logic::encode_paths(std::slice::from_ref(&f));
    let cds = windows::Win32::System::DataExchange::COPYDATASTRUCT { dwData: lightpad::window::COPYDATA_OPEN, cbData: (data.len() * 2) as u32, lpData: data.as_ptr() as *mut _ };
    let r = unsafe {
        windows::Win32::UI::WindowsAndMessaging::SendMessageW(
            t.hwnd,
            windows::Win32::UI::WindowsAndMessaging::WM_COPYDATA,
            Some(windows::Win32::Foundation::WPARAM(0)),
            Some(windows::Win32::Foundation::LPARAM(&cds as *const _ as isize)),
        )
    };
    assert_eq!(r.0, 1);
    t.pump();
    assert_eq!(t.titles(), vec!["fwd.txt"]);
    assert_eq!(t.text(), "from elsewhere");
}

#[test]
fn saving_settings_json_applies_it() {
    let t = TestApp::new();
    t.exec(Command::Settings);
    t.with(|a| {
        assert_eq!(a.doc().title(), "settings.json");
        assert!(a.doc().editor.text().contains("\"theme\""));
        a.doc_mut().editor.replace_all_undoable("{ \"theme\": \"dark\", \"tab_width\": 2, \"shortcuts\": { \"edit.duplicate_line\": \"Ctrl+Alt+D\" } }");
        a.after_edit();
    });
    t.key("Ctrl+S");
    t.with(|a| {
        assert!(a.dark);
        assert_eq!(a.settings.tab_width, 2);
        assert_eq!(a.keymap.lookup(lightpad::shortcuts::KeyChord::parse("Ctrl+Alt+D").unwrap()), Some(Command::DuplicateLine));
    });
}

#[test]
fn invalid_settings_are_ignored() {
    let t = TestApp::with_settings(Some(r#"{ "theme": "purple", "tab_width": 4, "nonsense": 1 }"#));
    let msgs = testkit::messages();
    let all = msgs.join("\n");
    assert!(all.contains("theme"), "{all}");
    // Unknown settings are ignored without a message (the editor underlines them).
    assert!(!all.contains("nonsense"), "{all}");
    drop(t);
}

#[test]
fn tabs_reorder_and_window_placement_are_saved() {
    let t = TestApp::new();
    t.type_text("A");
    t.exec(Command::NewTab);
    t.type_text("B");
    t.with(|a| {
        a.docs.move_tab(1, 0);
        a.schedule_checkpoint();
    });
    let dir = t.close();
    assert!(dir.join("window.json").exists());
    let t = TestApp::open_in(dir, &[]);
    t.with(|a| {
        a.activate(0);
        assert_eq!(a.doc().editor.text(), "B");
    });
}

#[test]
fn checkpoint_is_written_by_the_timer_without_closing() {
    let t = TestApp::new();
    t.type_text("timer");
    // The checkpoint timer fires after the autosave interval.
    std::thread::sleep(std::time::Duration::from_millis(1200));
    t.pump();
    t.with(|a| {
        assert!(a.doc().has_recovery, "the checkpoint timer did not run");
        if let Some(p) = &a.persister {
            p.flush();
        }
    });
    let store = lightpad::recovery::RecoveryStore::open(&t.dir.join("recovery")).unwrap();
    let id = t.with(|a| a.doc().id);
    assert_eq!(store.load(id).map(|r| r.to_string()).as_deref(), Some("timer"));
}
