//! Line ending and encoding commands, the status bar, menus, shortcuts and dialogs.

use super::*;

#[test]
fn line_ending_and_encoding_commands() {
    let t = TestApp::new();
    t.set_text("a\r\nb\r\n");
    t.exec(Command::EolLf);
    assert_eq!(t.text(), "a\nb\n");
    t.with(|a| {
        assert!(a.menu_checked(Command::EolLf.menu_id()));
        assert!(!a.menu_checked(Command::EolCrlf.menu_id()));
    });
    t.exec(Command::EncUtf16Le);
    t.with(|a| assert_eq!(a.doc().encoding, lightpad::encoding::Encoding::Utf16LeBom));
}

#[test]
fn insert_date_time_and_status_bar() {
    let t = TestApp::new();
    t.key("F5");
    let s = t.text();
    assert_eq!(s.len(), 19, "{s}");
    assert_eq!(&s[4..5], "-");
    t.with(|a| {
        a.render();
        assert!(!a.geom.status_hits.is_empty());
    });
}

#[test]
fn status_bar_language_popup_sets_language() {
    let t = TestApp::new();
    t.set_text("x = 1");
    testkit::expect(Prompt::Popup("Python".into()));
    t.with(|a| {
        a.render();
        let (r, _) = *a.geom.status_hits.iter().find(|(_, k)| *k == lightpad::app::logic::StatusKind::Language).unwrap();
        a.on_mouse_down(Button::Left, r.l + 3.0, r.t + 3.0, false, false, false);
        assert_eq!(a.current_lang(), Lang::Python);
        assert!(a.doc().language_locked);
    });
}

#[test]
fn menus_reflect_state() {
    let t = TestApp::new();
    t.with(|a| {
        assert!(!a.menu_enabled(Command::Undo.menu_id()));
        assert!(!a.menu_enabled(Command::ReopenClosed.menu_id()));
        assert!(!a.menu_enabled(Command::Reload.menu_id()));
    });
    t.type_text("x");
    t.with(|a| {
        assert!(a.menu_enabled(Command::Undo.menu_id()));
        let items = testkit::menu_items(a.menu);
        assert!(items.iter().any(|(l, _)| l == "Word Wrap"));
        assert!(items.iter().any(|(l, _)| l == "Markdown"));
    });
}

#[test]
fn shortcut_overrides_and_conflicts() {
    let t = TestApp::with_settings(Some(r#"{ "shortcuts": { "edit.duplicate_line": "Ctrl+Alt+D", "edit.delete_line": "" } }"#));
    t.set_text("a");
    t.key("Ctrl+Alt+D");
    assert_eq!(t.text(), "a\r\na");
    assert!(!t.key("Ctrl+Shift+K"));
    assert_eq!(t.text(), "a\r\na");
}

#[test]
fn about_and_font_dialogs_use_prompts() {
    let t = TestApp::new();
    t.exec(Command::About);
    let about = testkit::take_messages().remove(0);
    assert!(about.contains("Lightpad") && about.contains("Copyright © 2026 Simplest Soft."), "{about}");
    testkit::expect(Prompt::Font(Some(("Consolas".into(), 14.0))));
    t.exec(Command::ChooseFont);
    t.with(|a| {
        assert_eq!(a.settings.font_family, "Consolas");
        assert_eq!(a.settings.font_size, 14.0);
    });
}
