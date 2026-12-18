//! Find bar keyboard handling, its text fields, counters and edge cases; the Direct2D renderer.

use lightpad::app::Focus;
use lightpad::app::find::FindButton;
use lightpad::editor::Selection;
use lightpad::shortcuts::Command;
use lightpad::syntax::Lang;
use lightpad::testkit::TestApp;

fn field(t: &TestApp) -> String {
    t.with(|a| a.find.find.text())
}

/// Restores the clipboard text a test replaced.
struct ClipboardGuard(Option<String>, windows::Win32::Foundation::HWND);
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        if let Some(s) = &self.0 {
            lightpad::platform::clipboard_set(self.1, s);
        }
    }
}

#[test]
fn find_field_editing_keys() {
    let t = TestApp::new();
    let _guard = ClipboardGuard(lightpad::platform::clipboard_get(t.hwnd), t.hwnd);
    t.set_text("alpha beta gamma");
    t.set_caret(16);
    t.exec(Command::Find);
    t.with(|a| assert_eq!(a.focus, Focus::Find));
    t.key("Ctrl+A");
    t.type_text("one two three");
    t.key("Ctrl+Left");
    t.key("Left");
    t.key("Ctrl+Right");
    t.key("Right");
    t.key("Home");
    t.key("Shift+End");
    t.key("Ctrl+C");
    assert_eq!(lightpad::platform::clipboard_get(t.hwnd).as_deref(), Some("one two three"));
    t.key("End");
    t.key("Ctrl+Backspace");
    assert_eq!(field(&t), "one two ");
    t.key("Backspace");
    assert_eq!(field(&t), "one two");
    t.key("Home");
    t.key("Ctrl+Delete");
    assert_eq!(field(&t), "two");
    t.key("Delete");
    assert_eq!(field(&t), "wo");
    t.key("Ctrl+Z");
    assert_eq!(field(&t), "two");
    t.key("Ctrl+Y");
    assert_eq!(field(&t), "wo");
    // Cut, then paste the first line of the clipboard only.
    t.key("Home");
    t.key("Shift+End");
    t.key("Ctrl+X");
    assert_eq!(field(&t), "");
    lightpad::platform::clipboard_set(t.hwnd, "beta\nsecond line");
    t.key("Ctrl+V");
    assert_eq!(field(&t), "beta");
    // Copying an empty selection leaves the clipboard alone.
    t.key("End");
    t.key("Ctrl+C");
    assert_eq!(lightpad::platform::clipboard_get(t.hwnd).as_deref(), Some("beta\nsecond line"));
    // A key the field does not use is not handled.
    assert!(!t.key("F24"));
}

#[test]
fn text_field_ignores_control_chars_unused_ctrl_keys_and_an_empty_clipboard() {
    use lightpad::app::textinput::{InputEvent, TextInput};
    let t = TestApp::new();
    let _guard = ClipboardGuard(lightpad::platform::clipboard_get(t.hwnd), t.hwnd);
    let mut f = TextInput::default();
    assert!(matches!(f.char('a'), InputEvent::Changed));
    assert!(matches!(f.char('\u{8}'), InputEvent::None));
    assert!(matches!(f.char('\u{7F}'), InputEvent::None));
    assert!(matches!(f.key(t.hwnd, b'Q' as u16, true, false), InputEvent::None));
    unsafe {
        use windows::Win32::System::DataExchange::*;
        let mut tries = 0;
        while OpenClipboard(Some(t.hwnd)).is_err() {
            tries += 1;
            assert!(tries < 100, "the clipboard stayed busy");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        EmptyClipboard().unwrap();
        CloseClipboard().unwrap();
    }
    assert!(matches!(f.key(t.hwnd, b'V' as u16, true, false), InputEvent::Moved));
    assert_eq!(f.text(), "a");
}

#[test]
fn find_bar_option_keys_enter_and_tab() {
    let t = TestApp::new();
    t.set_text("x one one x");
    // Replace prefills the query with the word at the caret and focuses the replacement.
    t.exec(Command::Replace);
    assert_eq!(field(&t), "x");
    t.with(|a| {
        assert_eq!(a.focus, Focus::Replace);
        a.focus = Focus::Find;
    });
    t.key("Ctrl+A");
    t.type_text("one");
    t.set_caret(0);
    for k in ["Alt+C", "Alt+W", "Alt+R", "Alt+A"] {
        assert!(t.key(k), "{k}");
    }
    t.with(|a| assert!(a.find.case && a.find.word && a.find.regex && a.find.all_tabs));
    for k in ["Alt+C", "Alt+W", "Alt+R", "Alt+A"] {
        t.key(k);
    }
    // Alt with another letter is left to the menu bar.
    assert!(!t.key("Alt+Q"));
    t.key("Enter");
    t.with(|a| assert_eq!(a.doc().editor.primary(), Selection::new(2, 5)));
    t.key("Shift+Enter");
    // Tab moves between the fields of the replace bar.
    t.key("Tab");
    t.with(|a| assert_eq!(a.focus, Focus::Replace));
    t.type_text("1");
    t.key("Enter");
    assert_eq!(t.text(), "x one 1 x");
    t.key("Ctrl+Enter");
    assert_eq!(t.text(), "x 1 1 x");
    t.wait_work(10);
    // After the fields, Tab goes through every button of the bar, then back to the find field.
    t.key("Tab");
    t.with(|a| assert_eq!(a.focus, Focus::FindButton(FindButton::Case)));
    // Space and Enter press the focused button; typing does nothing there.
    t.key("Space");
    t.type_text(" ");
    t.with(|a| assert!(a.find.case));
    t.key("Enter");
    t.with(|a| assert!(!a.find.case));
    assert!(!t.key("Ctrl+Space"));
    assert!(!t.key("Left"));
    for _ in 0..9 {
        t.key("Tab");
    }
    t.with(|a| assert_eq!(a.focus, Focus::FindButton(FindButton::Close)));
    t.key("Tab");
    t.with(|a| assert_eq!(a.focus, Focus::Find));
    t.key("Shift+Tab");
    t.with(|a| assert_eq!(a.focus, Focus::FindButton(FindButton::Close)));
    // The focused button has a focus ring.
    t.with(|a| {
        a.focused = true;
        a.render();
    });
    let (r, accent) = t.with(|a| (a.find.hits.iter().find(|(_, b)| *b == FindButton::Close).unwrap().0, a.look.pal.accent));
    assert_eq!(t.pixel(r.l + 0.5, r.t + r.h() / 2.0), Some(accent));
    // Without the replace row, its controls leave the Tab order.
    t.with(|a| a.find.replace = false);
    t.key("Tab");
    t.with(|a| assert_eq!(a.focus, Focus::Find));
    t.key("Tab");
    t.key("Tab");
    t.with(|a| assert_eq!(a.focus, Focus::FindButton(FindButton::Word)));
    // Pressing Close returns to the editor.
    t.with(|a| a.focus = Focus::FindButton(FindButton::Close));
    t.key("Enter");
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
    // Go to line: the field and its close button.
    t.key("Ctrl+G");
    t.key("Tab");
    t.with(|a| assert_eq!(a.focus, Focus::FindButton(FindButton::Close)));
    t.type_text("x");
    t.key("Tab");
    t.with(|a| assert_eq!(a.focus, Focus::Goto));
    t.key("Escape");
    t.with(|a| assert_eq!(a.focus, Focus::Editor));
}

#[test]
fn find_prefill_counters_and_misses() {
    let t = TestApp::new();
    t.set_text("word other\nline two");
    // A selection spanning lines is not used as the query.
    t.with(|a| a.doc_mut().editor.set_selections(vec![Selection::new(0, 13)]));
    t.exec(Command::Find);
    assert_eq!(field(&t), "");
    t.with(|a| assert_eq!(a.match_counter(), ""));
    t.key("Escape");
    t.with(|a| a.doc_mut().editor.set_selections(vec![Selection::new(5, 10)]));
    t.exec(Command::Find);
    assert_eq!(field(&t), "other");
    t.with(|a| {
        a.find.matches_valid = false;
        a.render();
        assert_eq!(a.match_counter(), "1 of 1");
        a.doc_mut().editor.set_caret(0);
        assert_eq!(a.match_counter(), "1 results");
        a.find.searching = true;
        assert_eq!(a.match_counter(), "Searching...");
        a.find.searching = false;
    });
    t.key("Ctrl+A");
    t.type_text("missing");
    t.key("Enter");
    assert_eq!(t.with(|a| a.status_msg.clone()), "\"missing\" was not found.");
    t.with(|a| {
        a.render();
        assert_eq!(a.match_counter(), "No results");
    });
    // An invalid regular expression shows its error instead of a count.
    t.key("Alt+R");
    t.key("Ctrl+A");
    t.type_text("(");
    t.with(|a| assert!(!a.match_counter().is_empty() && !a.match_counter().contains("results")));
    t.key("Enter");
    t.key("Alt+R");
    // Find Next with an empty query opens the bar.
    t.key("Escape");
    t.with(|a| a.find.find.set_text(""));
    t.exec(Command::FindNext);
    t.with(|a| assert_eq!(a.focus, Focus::Find));
    // Go to line: text that is not a line number.
    t.key("Escape");
    t.exec(Command::GoToLine);
    t.type_text("abc");
    t.key("Enter");
    assert_eq!(t.with(|a| a.status_msg.clone()), "Enter a line number, optionally followed by :column.");
}

#[test]
fn find_in_all_tabs_wraps_around_to_the_starting_tab() {
    let t = TestApp::new();
    t.set_text("needle here");
    t.with(|a| a.new_tab());
    t.set_text("nothing");
    t.with(|a| a.new_tab());
    t.set_text("no match");
    t.with(|a| a.activate(0));
    t.set_caret(8);
    t.exec(Command::FindInTabs);
    t.with(|a| a.find.find.set_text("needle"));
    t.exec(Command::FindNext);
    t.with(|a| assert_eq!((a.ws.docs.active(), a.doc().editor.primary()), (0, Selection::new(0, 6))));
    t.set_caret(8);
    t.exec(Command::FindPrev);
    t.with(|a| assert_eq!((a.ws.docs.active(), a.doc().editor.primary()), (0, Selection::new(0, 6))));
}

#[test]
fn match_count_is_capped() {
    let t = TestApp::new();
    t.set_text(&"a".repeat(lightpad::app::find::MAX_MATCHES + 10));
    t.exec(Command::Find);
    t.type_text("a");
    t.with(|a| {
        a.render();
        assert!(a.find.truncated);
        assert!(a.match_counter().contains('+'), "{}", a.match_counter());
    });
}

#[test]
fn direct2d_renderer_draws_text_preview_and_strikethrough() {
    let t = TestApp::with_settings(Some(r#"{"renderer": "direct2d"}"#));
    t.with(|a| assert!(a.surface.is_d2d()));
    t.set_text("# Title\n\n~~struck~~ and *text*\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n");
    t.with(|a| a.set_language(Some(Lang::Markdown)));
    t.exec(Command::MarkdownPreview);
    t.render();
    // A resize recreates nothing but the target size; a second frame reuses everything.
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            t.hwnd,
            None,
            0,
            0,
            900,
            650,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER | windows::Win32::UI::WindowsAndMessaging::SWP_NOMOVE,
        );
    }
    t.with(|a| a.client = (880.0, 600.0));
    t.render();
    t.render();
    t.with(|a| {
        assert_eq!(a.surface.frame_size(), ((880.0 * a.scale).ceil() as u32, (600.0 * a.scale).ceil() as u32));
        assert!(a.surface.memory_dc().is_none());
    });
}
