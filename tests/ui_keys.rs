//! The keyboard shortcuts editor (F1): listing, filtering, changing, removing and resetting
//! shortcuts with the keyboard and the mouse, and saving them to settings.json.

use lightpad::app::App;
use lightpad::app::input::{Area, Button};
use lightpad::app::keys::KeysHit;
use lightpad::config::Settings;
use lightpad::shortcuts::{Command, KeyChord};
use lightpad::testkit::TestApp;
use lightpad::ui::gfx::RectF;
use windows::Win32::UI::WindowsAndMessaging::{IDC_ARROW, IDC_IBEAM};

fn mid(r: RectF) -> (f32, f32) {
    ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0)
}

fn press(a: &mut App, x: f32, y: f32) {
    a.on_mouse_down(Button::Left, x, y, false, false, false);
    a.on_mouse_up(Button::Left, x, y);
}

/// Where a part of the panel was drawn.
fn hit(a: &App, h: KeysHit) -> (f32, f32) {
    mid(a.keys.as_ref().unwrap().hits.iter().find(|(_, x)| *x == h).unwrap_or_else(|| panic!("{h:?} not drawn")).0)
}

fn visible(t: &TestApp) -> Vec<Command> {
    t.with(|a| a.keys.as_ref().unwrap().visible(&a.keymap))
}

fn chord(s: &str) -> KeyChord {
    KeyChord::parse(s).unwrap()
}

/// The shortcuts saved in settings.json.
fn saved(t: &TestApp) -> std::collections::BTreeMap<String, String> {
    let path = t.with(|a| a.settings_path.clone());
    let l = Settings::load(&path);
    assert!(l.errors.is_empty(), "{:?}", l.errors);
    l.settings.shortcuts
}

fn message(t: &TestApp) -> Option<(String, bool)> {
    t.with(|a| a.keys.as_ref().unwrap().message.clone())
}

#[test]
fn f1_lists_every_command_and_filters() {
    let t = TestApp::new();
    t.exec(Command::Find);
    assert!(t.key("F1"));
    t.with(|a| assert!(a.keys.is_some() && !a.find.open, "the panel replaces the find bar"));
    assert_eq!(visible(&t).len(), Command::ALL.len());
    t.render();
    if let Some(dir) = std::env::var_os("LIGHTPAD_FRAME_DUMP") {
        t.save_frame(&std::path::PathBuf::from(dir).join("keys-all.bmp"));
    }
    // By name, by id and by shortcut, ignoring case.
    t.type_text("duplicate");
    assert_eq!(visible(&t), vec![Command::DuplicateLine]);
    assert!(t.key("Escape"));
    t.type_text("edit.join");
    assert_eq!(visible(&t), vec![Command::JoinLines]);
    assert!(t.key("Escape"));
    t.type_text("ctrl+shift+t");
    assert_eq!(visible(&t), vec![Command::ReopenClosed, Command::PrevTab], "Ctrl+Shift+T and Ctrl+Shift+Tab");
    // Editing keys work in the filter field.
    assert!(t.key("Ctrl+A"));
    assert!(t.key("Backspace"));
    assert_eq!(visible(&t).len(), Command::ALL.len());
    t.type_text("zzz");
    assert!(visible(&t).is_empty());
    t.render();
    // Esc clears the filter, then closes the panel.
    assert!(t.key("Escape"));
    t.with(|a| assert!(a.keys.is_some()));
    assert!(t.key("Escape"));
    t.with(|a| assert!(a.keys.is_none()));
    // F1 toggles.
    t.key("F1");
    t.key("F1");
    t.with(|a| assert!(a.keys.is_none()));
}

#[test]
fn change_a_shortcut_with_the_keyboard() {
    let t = TestApp::new();
    t.key("F1");
    t.type_text("duplicate");
    assert!(t.key("Enter"));
    t.with(|a| assert_eq!(a.keys.as_ref().unwrap().recording, Some(Command::DuplicateLine)));
    t.render();
    if let Some(dir) = std::env::var_os("LIGHTPAD_FRAME_DUMP") {
        t.save_frame(&std::path::PathBuf::from(dir).join("keys-recording.bmp"));
    }
    // Keys that cannot be shortcuts are refused, and typing does not reach the filter.
    assert!(t.key("Q"));
    assert!(message(&t).unwrap().1);
    t.type_text("q");
    t.with(|a| assert_eq!(a.keys.as_ref().unwrap().filter.text(), "duplicate"));
    assert!(t.key("Ctrl+Alt+D"));
    t.with(|a| {
        assert_eq!(a.keys.as_ref().unwrap().recording, None);
        assert_eq!(a.keymap.lookup(chord("Ctrl+Alt+D")), Some(Command::DuplicateLine));
        assert_eq!(a.keymap.lookup(chord("Ctrl+Shift+D")), None);
    });
    assert_eq!(saved(&t).get("edit.duplicate_line").map(String::as_str), Some("Ctrl+Alt+D"));
    let (m, err) = message(&t).unwrap();
    assert!(!err && m.contains("Ctrl+Alt+D"), "{m}");
    t.render();
    if let Some(dir) = std::env::var_os("LIGHTPAD_FRAME_DUMP") {
        t.save_frame(&std::path::PathBuf::from(dir).join("keys-changed.bmp"));
    }
    // The new shortcut works in the editor once the panel is closed.
    t.key("Escape");
    t.key("Escape");
    t.set_text("a");
    t.key("Ctrl+Alt+D");
    assert_eq!(t.text(), "a\r\na");
    // Taking another command's shortcut removes it there and says so.
    t.key("F1");
    t.type_text("duplicate");
    t.key("Enter");
    t.key("Ctrl+N");
    let (m, _) = message(&t).unwrap();
    assert!(m.contains("New"), "{m}");
    let s = saved(&t);
    assert_eq!(s.get("file.new").map(String::as_str), Some(""));
    assert_eq!(s.get("edit.duplicate_line").map(String::as_str), Some("Ctrl+N"));
    // Esc while recording cancels only the recording.
    t.key("Enter");
    t.key("Escape");
    t.with(|a| {
        let p = a.keys.as_ref().unwrap();
        assert!(p.recording.is_none());
    });
    // Shift+Delete removes the shortcut, Shift+Backspace resets it.
    t.key("Shift+Delete");
    assert_eq!(saved(&t).get("edit.duplicate_line").map(String::as_str), Some(""));
    assert!(message(&t).unwrap().0.contains("no shortcut"));
    t.key("Shift+Backspace");
    assert!(!saved(&t).contains_key("edit.duplicate_line"));
    t.with(|a| assert_eq!(a.keymap.lookup(chord("Ctrl+Shift+D")), Some(Command::DuplicateLine)));
    // The menu shows the new shortcut (it is rebuilt with the keymap).
    t.with(|a| assert_eq!(a.keymap.display_for(Command::NewTab), ""));
}

#[test]
fn list_navigation_and_other_commands() {
    let t = TestApp::new();
    t.key("F1");
    t.render();
    let sel = |t: &TestApp| t.with(|a| (a.keys.as_ref().unwrap().selected, a.keys.as_ref().unwrap().scroll));
    t.key("Down");
    t.key("Down");
    assert_eq!(sel(&t).0, 2);
    t.key("Up");
    assert_eq!(sel(&t).0, 1);
    t.key("Up");
    t.key("Up");
    assert_eq!(sel(&t).0, 0);
    let rows = t.with(|a| a.keys_rows_visible());
    t.key("PageDown");
    assert_eq!(sel(&t), (rows, 1));
    t.key("Ctrl+End");
    assert_eq!(sel(&t).0, Command::ALL.len() - 1);
    t.render();
    t.key("PageUp");
    t.key("Ctrl+Home");
    assert_eq!(sel(&t), (0, 0));
    // Home and End without Ctrl move in the filter field.
    t.type_text("ab");
    t.key("Home");
    t.key("End");
    t.key("Escape");
    // Shortcuts of other commands still work and close the panel.
    let n = t.tab_count();
    assert!(t.key("Ctrl+N"));
    assert_eq!(t.tab_count(), n + 1);
    t.with(|a| assert!(a.keys.is_none()));
    // So does a menu command.
    t.key("F1");
    t.exec(Command::WordWrap);
    t.with(|a| assert!(a.keys.is_none()));
    // Typed text is not inserted into the document while the panel is open.
    t.key("F1");
    t.type_text("x");
    assert_eq!(t.text(), "");
    t.with(|a| a.on_char(0x08));
}

#[test]
fn change_remove_and_reset_with_the_mouse() {
    let t = TestApp::new();
    t.key("F1");
    t.type_text("join");
    t.render();
    t.with(|a| {
        // A click selects; the Change button starts recording.
        let (x, y) = hit(a, KeysHit::Row(0));
        press(a, x, y);
        assert_eq!(a.keys.as_ref().unwrap().selected, 0);
    });
    t.render();
    t.with(|a| {
        let (x, y) = hit(a, KeysHit::Change(0));
        assert_eq!(a.cursor_for(x, y), IDC_ARROW);
        a.on_mouse_move(x, y);
        assert_eq!(a.keys.as_ref().unwrap().hover, Some(KeysHit::Change(0)));
        press(a, x, y);
        assert_eq!(a.keys.as_ref().unwrap().recording, Some(Command::JoinLines));
    });
    t.render();
    t.key("Alt+J");
    assert_eq!(saved(&t).get("edit.join_lines").map(String::as_str), Some("Alt+J"));
    t.render();
    t.with(|a| {
        let (x, y) = hit(a, KeysHit::Remove(0));
        press(a, x, y);
    });
    assert_eq!(saved(&t).get("edit.join_lines").map(String::as_str), Some(""));
    t.render();
    t.with(|a| {
        // Without a shortcut there is no Remove button; Reset brings the default back.
        assert!(!a.keys.as_ref().unwrap().hits.iter().any(|(_, h)| *h == KeysHit::Remove(0)));
        let (x, y) = hit(a, KeysHit::Reset(0));
        press(a, x, y);
    });
    assert!(saved(&t).is_empty());
    t.render();
    t.with(|a| {
        // Unchanged: no Reset button.
        assert!(!a.keys.as_ref().unwrap().hits.iter().any(|(_, h)| *h == KeysHit::Reset(0)));
        // Double-click on a row records too.
        let (x, y) = hit(a, KeysHit::Row(0));
        a.mouse.last_click = None;
        press(a, x, y);
        press(a, x, y);
        assert_eq!(a.keys.as_ref().unwrap().recording, Some(Command::JoinLines));
        // A click elsewhere in the panel cancels it; the filter has an I-beam.
        let (fx, fy) = hit(a, KeysHit::Filter);
        assert_eq!(a.cursor_for(fx, fy), IDC_IBEAM);
        a.mouse.last_click = None;
        press(a, fx, fy);
        assert!(a.keys.as_ref().unwrap().recording.is_none());
        let g = a.geom.content;
        assert_eq!(a.area_at(g.l + 5.0, g.b - 5.0), Area::Keys(KeysHit::Body));
        press(a, g.l + 5.0, g.b - 5.0);
        a.on_mouse_leave();
        assert_eq!(a.keys.as_ref().unwrap().hover, None);
        // The close button.
        let (cx, cy) = hit(a, KeysHit::Close);
        press(a, cx, cy);
        assert!(a.keys.is_none());
    });
    // A click outside the panel (the tab bar) closes it.
    t.key("F1");
    t.render();
    t.with(|a| {
        let s = a.geom.tabs[0];
        press(a, s.x + 10.0, a.geom.tab_bar.t + 8.0);
        assert!(a.keys.is_none());
    });
}

#[test]
fn wheel_scrolls_the_list() {
    let t = TestApp::new();
    t.key("F1");
    t.render();
    t.with(|a| {
        let (x, y) = mid(a.geom.content);
        a.on_wheel(-120, false, false, false, x, y);
        assert_eq!(a.keys.as_ref().unwrap().scroll, 3);
        a.on_wheel(-120 * 100, false, false, false, x, y);
        let max = Command::ALL.len() - a.keys_rows_visible();
        assert_eq!(a.keys.as_ref().unwrap().scroll, max);
        a.on_wheel(120, true, false, false, x, y);
        assert_eq!(a.keys.as_ref().unwrap().scroll, max);
        a.on_wheel(120 * 100, false, false, false, x, y);
        assert_eq!(a.keys.as_ref().unwrap().scroll, 0);
    });
    t.render();
}

#[test]
fn empty_list_commands_without_a_default_and_errors_on_screen() {
    let t = TestApp::new();
    t.key("F1");
    // Nothing matches: the row keys do nothing.
    t.type_text("zzz");
    for k in ["Enter", "Shift+Delete", "Shift+Backspace", "Down"] {
        assert!(t.key(k));
    }
    assert!(saved(&t).is_empty());
    t.with(|a| assert!(a.keys.as_ref().unwrap().recording.is_none()));
    // A command without a default shortcut gets one; the row shows "(default: none)".
    t.key("Escape");
    t.type_text("reload from");
    t.key("Enter");
    t.key("Q");
    t.render();
    assert!(message(&t).unwrap().1);
    t.key("Ctrl+Alt+R");
    assert_eq!(saved(&t).get("file.reload").map(String::as_str), Some("Ctrl+Alt+R"));
    t.with(|a| assert!(a.keymap.is_changed(Command::Reload)));
    t.render();
}
