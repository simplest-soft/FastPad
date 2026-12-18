//! Keyboard edge cases: modifier keys alone, commands from the find bar, caret motions, scrolling
//! with Ctrl+arrows, the classic Shift+Delete / Shift+Insert / Ctrl+Insert clipboard keys, keys
//! left to Windows, and characters that are not typed (lone surrogates, the comparison view).

use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[test]
fn modifier_keys_alone_are_left_to_windows() {
    let t = TestApp::new();
    for vk in [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN] {
        assert!(!t.with(|a| a.on_key_down(vk.0, false, false, false)), "{vk:?}");
    }
}

#[test]
fn tab_commands_work_from_the_find_bar() {
    let t = TestApp::new();
    t.exec(Command::Find);
    let n = t.tab_count();
    assert!(t.key("Ctrl+N"));
    assert_eq!(t.tab_count(), n + 1);
}

#[test]
fn escape_with_nothing_to_close_is_left_to_windows() {
    let t = TestApp::new();
    t.set_text("abc");
    assert!(!t.key("Escape"));
}

#[test]
fn arrows_and_home_move_by_character_word_and_line() {
    let t = TestApp::new();
    t.set_text("hello big world");
    t.set_caret(15);
    for (chord, caret) in [("Left", 14), ("Ctrl+Left", 10), ("Right", 11), ("Ctrl+Right", 15), ("Home", 0)] {
        assert!(t.key(chord), "{chord}");
        assert_eq!(t.caret(), caret, "{chord}");
    }
}

#[test]
fn ctrl_up_and_down_scroll_without_moving_the_caret() {
    let t = TestApp::new();
    t.set_text(&"line\n".repeat(300));
    t.render();
    assert!(t.key("Ctrl+Down"));
    assert!(t.key("Ctrl+Down"));
    t.with(|a| assert_eq!(a.doc().view.scroll_line, 2.0));
    assert!(t.key("Ctrl+Up"));
    t.with(|a| assert_eq!(a.doc().view.scroll_line, 1.0));
    assert_eq!(t.caret(), 0);
}

#[test]
fn shift_delete_cuts_and_ctrl_or_shift_insert_copy_and_paste() {
    let t = TestApp::new();
    t.set_text("abc");
    t.exec(Command::SelectAll);
    assert!(t.key("Ctrl+Insert"));
    assert_eq!(t.text(), "abc");
    assert!(t.key("Shift+Delete"));
    assert_eq!(t.text(), "");
    assert!(t.key("Shift+Insert"));
    assert!(t.key("Shift+Insert"));
    assert_eq!(t.text(), "abcabc");
}

#[test]
fn unbound_ctrl_enter_and_ctrl_tab_are_left_to_windows() {
    let t = TestApp::with_settings(Some(r#"{"shortcuts": {"tab.next": ""}}"#));
    t.set_text("x");
    assert!(!t.key("Ctrl+Enter"));
    assert!(!t.key("Ctrl+Tab"));
    assert_eq!(t.text(), "x");
}

#[test]
fn a_lone_low_surrogate_types_nothing() {
    let t = TestApp::new();
    t.with(|a| a.on_char(0xDC00));
    assert_eq!(t.text(), "");
}

#[test]
fn typing_does_nothing_in_the_comparison() {
    let t = TestApp::new();
    t.set_text("a\n");
    t.exec(Command::NewTab);
    t.set_text("b\n");
    testkit::expect(Prompt::Popup("Compare with Untitled 1".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.with(|a| {
        assert!(a.compare.is_some());
        a.focus = lightpad::app::Focus::Editor;
        a.on_char('z' as u16);
    });
    assert_eq!(t.text(), "b\n");
}

#[test]
fn the_ime_is_told_the_caret_position_only_when_it_moves() {
    let t = TestApp::new();
    t.set_text("abc");
    t.render();
    t.with(|a| {
        a.ime_position();
        let first = a.mouse.ime_pos;
        assert!(first.is_some());
        a.ime_position();
        assert_eq!(a.mouse.ime_pos, first);
    });
}

#[test]
fn keys_for_a_go_to_field_that_is_gone_reach_the_editor() {
    let t = TestApp::new();
    t.set_text("abc");
    t.set_caret(3);
    t.exec(Command::GoToLine);
    t.with(|a| {
        a.find.goto = None;
        assert_eq!(a.focus, lightpad::app::Focus::Goto);
    });
    assert!(t.key("Left"));
    assert_eq!(t.caret(), 2);
}
