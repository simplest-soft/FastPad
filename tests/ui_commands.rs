//! Commands from the menus and shortcuts not covered by the feature tests, and menu states.

use lightpad::encoding::{Encoding, LineEnding};
use lightpad::platform::Answer;
use lightpad::shortcuts::Command;
use lightpad::syntax::Lang;
use lightpad::testkit::{self, Prompt, TestApp};
use lightpad::ui::menu;
use windows::Win32::UI::WindowsAndMessaging::*;

fn status(t: &TestApp) -> String {
    t.with(|a| a.status_msg.clone())
}

fn file(t: &TestApp, name: &str, text: &str) -> std::path::PathBuf {
    let p = t.dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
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
fn file_and_tab_commands() {
    let t = TestApp::new();
    let a = file(&t, "a.txt", "alpha");
    let b = file(&t, "b.txt", "beta");
    // Open (the dialog starts in the folder of the current file).
    testkit::expect(Prompt::Open(vec![a.clone(), b.clone()]));
    t.exec(Command::Open);
    assert_eq!(t.tab_count(), 2);
    t.exec(Command::PrevTab);
    assert!(t.titles().iter().any(|x| x.starts_with("a.txt")));
    t.exec(Command::NextTab);

    // Save All saves every modified tab.
    t.type_text("+");
    t.exec(Command::PrevTab);
    t.type_text("+");
    t.exec(Command::SaveAll);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "+alpha");
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "+beta");
    // Save As writes a copy under a new name.
    let c = t.dir.join("c.txt");
    testkit::expect(Prompt::Save(Some(c.clone())));
    t.exec(Command::SaveAs);
    assert_eq!(std::fs::read_to_string(&c).unwrap(), "+beta");

    // Copy Path (the clipboard is restored afterwards) and Open Containing Folder.
    let _guard = ClipboardGuard(lightpad::platform::clipboard_get(t.hwnd), t.hwnd);
    t.exec(Command::CopyPath);
    assert_eq!(lightpad::platform::clipboard_get(t.hwnd).as_deref(), Some(c.display().to_string().as_str()));
    assert_eq!(status(&t), "Path copied.");
    t.exec(Command::OpenFolder);
    assert!(testkit::opened().iter().any(|o| o.starts_with("explorer:") && o.ends_with("c.txt")));

    // Close Others keeps the active tab; Close All leaves one empty tab.
    t.exec(Command::CloseOthers);
    assert_eq!(t.tab_count(), 1);
    testkit::expect(Prompt::Open(vec![a.clone(), b.clone()]));
    t.exec(Command::Open);
    t.exec(Command::CloseAll);
    assert_eq!(t.tab_count(), 1);
    assert_eq!(t.text(), "");
    // An untitled tab has no path to copy or show.
    t.exec(Command::CopyPath);
    t.exec(Command::OpenFolder);

    // Exit asks the window to close.
    t.with(|a| a.exec(Command::Exit));
    let mut msg = MSG::default();
    assert!(unsafe { PeekMessageW(&mut msg, Some(t.hwnd), WM_CLOSE, WM_CLOSE, PM_REMOVE) }.as_bool());
}

#[test]
fn reopen_with_an_encoding() {
    let t = TestApp::new();
    t.exec(Command::ReopenUtf8);
    assert_eq!(status(&t), "Reopen with encoding needs a saved file.");
    let p = file(&t, "le.txt", "");
    std::fs::write(&p, [0x68, 0x00, 0x69, 0x00]).unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    t.exec(Command::ReopenUtf16Le);
    assert_eq!(t.text(), "hi");
    t.with(|a| assert_eq!(a.doc().encoding, Encoding::Utf16Le));
    t.exec(Command::ReopenUtf16Be);
    assert_eq!(t.text(), "\u{6800}\u{6900}");
    // Unsaved changes: the user is asked first.
    t.type_text("x");
    testkit::expect(Prompt::Message(Answer::No));
    t.exec(Command::ReopenAnsi);
    assert!(t.text().starts_with('x'));
    testkit::expect(Prompt::Message(Answer::Yes));
    t.exec(Command::ReopenAnsi);
    assert_eq!(t.text(), "h\0i\0");
    t.with(|a| assert_eq!(a.doc().encoding, Encoding::Windows1252));
}

#[test]
fn line_editing_commands() {
    let t = TestApp::new();
    t.set_text("b\nA line\n\tTabbed  \n");
    t.set_caret(2);
    t.exec(Command::SelectLine);
    t.with(|a| assert_eq!(a.doc().editor.selected_text("\n"), "A line\n"));
    t.exec(Command::MoveLineUp);
    assert_eq!(t.text(), "A line\nb\n\tTabbed  \n");
    t.exec(Command::JoinLines);
    assert!(t.text().starts_with("A line b"), "{:?}", t.text());
    t.exec(Command::SelectAll);
    t.exec(Command::Indent);
    t.exec(Command::Unindent);
    t.exec(Command::LowerCase);
    assert!(t.text().starts_with("a line b"));
    t.exec(Command::TitleCase);
    assert!(t.text().starts_with("A Line B"));
    t.exec(Command::TrimTrailing);
    assert!(!t.text().contains("  \n"));
    t.exec(Command::TabsToSpaces);
    assert!(!t.text().contains('\t'));
    t.exec(Command::SpacesToTabs);
    t.set_caret(t.text().len());
    t.exec(Command::AddCaretAbove);
    t.with(|a| assert_eq!(a.doc().editor.selections().len(), 2));
}

#[test]
fn view_line_ending_and_encoding_commands() {
    let t = TestApp::new();
    t.set_text("a\nb\n");
    t.exec(Command::EolCr);
    assert_eq!(t.text(), "a\rb\r");
    t.exec(Command::EolCrlf);
    assert_eq!(t.text(), "a\r\nb\r\n");
    for (c, e) in
        [(Command::EncUtf8Bom, Encoding::Utf8Bom), (Command::EncUtf16Be, Encoding::Utf16BeBom), (Command::EncAnsi, Encoding::Windows1252), (Command::EncUtf8, Encoding::Utf8)]
    {
        t.exec(c);
        t.with(|a| assert_eq!(a.doc().encoding, e));
    }
    // For a file, a new encoding is an unsaved change.
    let p = file(&t, "enc.txt", "x");
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    t.exec(Command::EncUtf8Bom);
    t.with(|a| assert!(a.doc().is_dirty()));

    let before = t.with(|a| (a.settings.line_numbers, a.settings.highlight_current_line, a.settings.show_status_bar));
    for c in [Command::LineNumbers, Command::HighlightLine, Command::StatusBar] {
        t.exec(c);
    }
    let after = t.with(|a| (a.settings.line_numbers, a.settings.highlight_current_line, a.settings.show_status_bar));
    assert_eq!(after, (!before.0, !before.1, !before.2));
    t.exec(Command::ZoomOut);
    t.with(|a| assert_eq!(a.look.zoom, -1.0));
    t.exec(Command::ThemeDark);
    t.with(|a| assert!(a.look.dark));
    t.exec(Command::ThemeSystem);
    // Find next/previous with nothing to find, and compare navigation without a comparison.
    for c in [Command::FindNext, Command::FindPrev, Command::PrevDiff, Command::CompareRefresh, Command::CloseCompare] {
        t.exec(c);
    }
    t.render();
}

#[test]
fn markdown_files_open_with_the_preview() {
    let t = TestApp::new();
    let md = file(&t, "notes.md", "# Notes\n\nText.\n");
    let txt = file(&t, "notes.txt", "# Notes\n");
    t.with(|a| a.open_paths(std::slice::from_ref(&md)));
    t.with(|a| assert!(a.doc().preview && a.preview_visible()));
    t.render();
    t.with(|a| assert!(a.geom.preview.is_some()));
    // Closing the preview sticks: opening the file again only activates its tab.
    t.exec(Command::MarkdownPreview);
    t.with(|a| a.open_paths(std::slice::from_ref(&md)));
    t.with(|a| assert!(!a.doc().preview));
    // Other files open without it.
    t.with(|a| a.open_paths(std::slice::from_ref(&txt)));
    t.with(|a| assert!(!a.doc().preview && !a.preview_visible()));
}

#[test]
fn menu_check_and_enabled_states() {
    let t = TestApp::new();
    let p = file(&t, "s.md", "# x");
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    // Every command can be asked for its state.
    let states: Vec<(bool, bool)> = t.with(|a| Command::ALL.iter().map(|c| (a.menu_checked(c.menu_id()), a.menu_enabled(c.menu_id()))).collect());
    assert_eq!(states.len(), Command::ALL.len());
    t.with(|a| {
        assert!(a.menu_checked(Command::EolCrlf.menu_id()));
        assert!(!a.menu_checked(Command::EolCr.menu_id()));
        assert!(a.menu_checked(Command::EncUtf8.menu_id()));
        assert!(a.menu_checked(Command::ThemeSystem.menu_id()) || a.menu_checked(Command::ThemeLight.menu_id()) || a.menu_checked(Command::ThemeDark.menu_id()));
        // Language items: automatic until a language is chosen.
        assert!(a.menu_checked(menu::LANG_AUTO_ID));
        assert!(!a.menu_checked(menu::lang_menu_id(Lang::Markdown)));
        a.set_language(Some(Lang::Markdown));
        assert!(a.menu_checked(menu::lang_menu_id(Lang::Markdown)));
        assert!(!a.menu_checked(menu::LANG_AUTO_ID));
        // Unknown ids are neither checked nor a command.
        assert!(!a.menu_checked(1));
    });
    t.with(|a| a.doc_mut().line_ending = LineEnding::Cr);
    t.with(|a| assert!(a.menu_checked(Command::EolCr.menu_id())));
}

#[test]
fn theme_choice_is_remembered() {
    let t = TestApp::with_settings(Some("{\n    // My settings.\n    \"font_size\": 12\n}\n"));
    let path = t.with(|a| a.settings_path.clone());
    t.exec(Command::ThemeDark);
    let saved = std::fs::read_to_string(&path).unwrap();
    assert!(saved.contains("// My settings.") && saved.contains("\"font_size\": 12"), "{saved}");
    assert_eq!(lightpad::config::Settings::load(&path).settings.theme, lightpad::config::Theme::Dark);
    // The next start is dark.
    let dir = t.close();
    let t = TestApp::open_in(dir, &[]);
    t.with(|a| assert!(a.look.dark && a.settings.theme == lightpad::config::Theme::Dark));
    t.exec(Command::ThemeLight);
    assert_eq!(lightpad::config::Settings::load(&path).settings.theme, lightpad::config::Theme::Light);
    t.exec(Command::ThemeSystem);
    assert_eq!(lightpad::config::Settings::load(&path).settings.theme, lightpad::config::Theme::System);
}

#[test]
fn unknown_settings_are_ignored_and_underlined_with_a_tooltip() {
    let t = TestApp::with_settings(Some("{\n    \"nope\": 1,\n    \"theme\": \"light\"\n}\n"));
    // No error report at start.
    t.pump();
    t.with(|a| assert!(a.settings_errors.is_empty(), "{:?}", a.settings_errors));
    assert!(testkit::messages().is_empty(), "{:?}", testkit::messages());
    // Other files are not marked, even with the same text.
    let other = file(&t, "other.json", "{\n    \"nope\": 1\n}\n");
    t.with(|a| a.open_paths(std::slice::from_ref(&other)));
    t.render();
    t.with(|a| assert!(a.settings_marks().is_empty()));
    t.exec(Command::Settings);
    t.render();
    let marks = t.with(|a| a.settings_marks());
    assert_eq!(marks.len(), 1);
    assert_eq!((marks[0].0, marks[0].1), (6, 12));
    assert!(marks[0].2.contains("\"nope\"") && marks[0].2.contains("ignores"), "{}", marks[0].2);
    // The key's row: find the underline and hover over the key.
    let (row_t, row_b, l, r, err) = t.with(|a| {
        let p = &a.view.placed[1];
        let m = a.look.fonts.m;
        (a.geom.text.t + p.y, a.geom.text.t + p.y + p.entry.height(&m), a.geom.text.l, a.geom.text.l + 200.0, a.look.pal.error)
    });
    let underlined = t.with(|a| {
        a.render();
        let mut n = 0;
        for py in ((row_t * a.scale) as i32)..((row_b * a.scale) as i32) {
            for px in ((l * a.scale) as i32)..((r * a.scale) as i32) {
                if a.surface.pixel(px, py) == Some(err) {
                    n += 1;
                }
            }
        }
        n
    });
    assert!(underlined > 10, "underline pixels: {underlined}");
    let mid = (row_t + row_b) / 2.0;
    let hit = t.with(|a| {
        let mut x = l;
        while x < r {
            a.on_mouse_move(x, mid);
            if a.hover_tip.is_some() {
                return Some(x);
            }
            x += 2.0;
        }
        None
    });
    let x = hit.expect("a tooltip over the key");
    // Drawn below the mouse, with a border.
    let rect = t.with(|a| a.hover_tip_rect().unwrap());
    assert!(rect.t > mid);
    let border = t.with(|a| a.look.pal.input_border);
    assert_eq!(t.pixel(rect.l + 0.5, rect.t + 0.5), Some(border));
    // Moving off the key (to the value), leaving, typing or clicking hides it.
    t.with(|a| a.on_mouse_move(r, mid));
    t.with(|a| assert!(a.hover_tip.is_none()));
    for hide in 0..4 {
        t.with(|a| a.on_mouse_move(x, mid));
        t.with(|a| assert!(a.hover_tip.is_some()));
        t.with(|a| match hide {
            0 => a.on_mouse_leave(),
            1 => {
                a.on_key_down(0x23, false, false, false);
            }
            2 => a.on_wheel(-120, false, false, false, x, mid),
            _ => a.on_mouse_down(lightpad::app::input::Button::Left, x, mid, false, false, false),
        });
        t.with(|a| assert!(a.hover_tip.is_none(), "hide {hide}"));
        t.with(|a| a.on_mouse_up(lightpad::app::input::Button::Left, x, mid));
    }
    // Rows under the tooltip are drawn again once it is gone.
    t.render();
    t.assert_frame_matches_full_repaint("tooltip hidden");
    // Saving says which settings were ignored, without an error dialog.
    t.set_caret(0);
    t.key("Ctrl+End");
    t.type_text(" ");
    t.key("Ctrl+S");
    t.pump();
    assert!(status(&t).contains("Unknown settings ignored: \"nope\""), "{}", status(&t));
    t.with(|a| assert!(a.settings_errors.is_empty(), "{:?}", a.settings_errors));
    assert!(testkit::messages().is_empty(), "{:?}", testkit::messages());
    // Fixing the key removes the underline.
    t.with(|a| {
        a.doc_mut().editor.set_selections(vec![lightpad::editor::Selection::new(6, 12)]);
    });
    t.type_text("\"tab_width\"");
    t.render();
    t.with(|a| assert!(a.settings_marks().is_empty()));
}
