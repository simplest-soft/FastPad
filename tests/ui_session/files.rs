//! Opening, reloading and saving files, settings and window placement.

use super::*;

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
        assert_eq!(a.ws.docs.len(), 2);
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
        assert!(a.look.dark);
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
        a.ws.docs.move_tab(1, 0);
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
        a.persist.flush();
    });
    let store = lightpad::recovery::RecoveryStore::open(&t.dir.join("recovery")).unwrap();
    let id = t.with(|a| a.doc().id);
    assert_eq!(store.load(id).map(|r| r.to_string()).as_deref(), Some("timer"));
}
