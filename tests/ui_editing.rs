//! UI tests: editing, find/replace, clipboard, view. Run with
//! `cargo test --release --features testkit -- --test-threads=1`.

use lightpad::editor::Selection;
use lightpad::platform::Answer;
use lightpad::shortcuts::Command;
use lightpad::testkit::{self, Prompt, TestApp};

#[test]
fn typing_undo_redo() {
    let t = TestApp::new();
    assert_eq!(t.tab_count(), 1);
    t.type_text("hello world");
    assert_eq!(t.text(), "hello world");
    t.key("Ctrl+Z");
    // A space seals the typing group: "world" is undone first.
    assert_eq!(t.text(), "hello ");
    t.key("Ctrl+Z");
    assert_eq!(t.text(), "");
    t.key("Ctrl+Y");
    assert_eq!(t.text(), "hello ");
    t.with(|a| assert!(a.doc().is_dirty()));
}

#[test]
fn enter_auto_indents_with_document_line_ending() {
    let t = TestApp::new();
    t.type_text("    a\nb");
    assert_eq!(t.text(), "    a\r\n    b");
}

#[test]
fn surrogate_pairs_and_emoji_type_as_one_char() {
    let t = TestApp::new();
    t.type_text("a😀b");
    assert_eq!(t.text(), "a😀b");
    t.key("Left");
    t.key("Left");
    assert_eq!(t.caret(), 1);
    t.key("Backspace");
    assert_eq!(t.text(), "😀b");
}

#[test]
fn caret_movement_and_selection() {
    let t = TestApp::new();
    t.set_text("one two\nthree");
    t.key("Ctrl+Right");
    assert_eq!(t.caret(), 4);
    t.key("Shift+End");
    t.with(|a| assert_eq!(a.doc().editor.primary(), Selection::new(4, 7)));
    t.key("Down");
    assert_eq!(t.caret(), 13); // column 7 clamps to the end of "three"
    t.key("Ctrl+Home");
    assert_eq!(t.caret(), 0);
    t.key("Ctrl+End");
    assert_eq!(t.caret(), 13);
    t.key("Ctrl+A");
    t.with(|a| assert_eq!(a.doc().editor.primary(), Selection::new(0, 13)));
    t.key("Escape");
    t.with(|a| assert!(!a.doc().editor.has_selection()));
}

#[test]
fn vertical_movement_keeps_goal_column() {
    let t = TestApp::new();
    t.set_text("abcdef\nab\nabcdef");
    t.set_caret(5);
    t.key("Down");
    assert_eq!(t.caret(), 9); // end of "ab"
    t.key("Down");
    assert_eq!(t.caret(), 15); // back to column 5
}

#[test]
fn multiple_carets_type_everywhere() {
    let t = TestApp::new();
    t.set_text("a\nb\nc");
    t.exec(Command::AddCaretBelow);
    t.exec(Command::AddCaretBelow);
    t.with(|a| assert_eq!(a.doc().editor.selections().len(), 3));
    t.type_text("-");
    assert_eq!(t.text(), "-a\n-b\n-c");
    t.key("Escape");
    t.with(|a| assert_eq!(a.doc().editor.selections().len(), 1));
}

#[test]
fn line_operations_by_shortcut() {
    let t = TestApp::new();
    t.set_text("one\ntwo\nthree");
    t.key("Ctrl+Shift+D");
    assert_eq!(t.text(), "one\none\ntwo\nthree");
    t.key("Ctrl+Shift+K");
    assert_eq!(t.text(), "one\ntwo\nthree");
    // The caret is on "two" after deleting the duplicate.
    t.key("Ctrl+Shift+Down");
    assert_eq!(t.text(), "one\nthree\ntwo");
    t.with(|a| a.doc_mut().editor.select_all());
    t.exec(Command::UpperCase);
    assert_eq!(t.text(), "ONE\nTHREE\nTWO");
}

#[test]
fn tab_indents_selected_lines() {
    let t = TestApp::new();
    t.set_text("a\nb");
    t.key("Ctrl+A");
    t.key("Tab");
    assert_eq!(t.text(), "    a\n    b");
    t.key("Shift+Tab");
    assert_eq!(t.text(), "a\nb");
}

/// Saves and restores the user's clipboard text around a test.
struct ClipboardGuard(Option<String>, windows::Win32::Foundation::HWND);
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        if let Some(s) = &self.0 {
            lightpad::platform::clipboard_set(self.1, s);
        }
    }
}

#[test]
fn clipboard_copy_cut_paste_and_whole_line() {
    let t = TestApp::new();
    let _g = ClipboardGuard(lightpad::platform::clipboard_get(t.hwnd), t.hwnd);
    t.set_text("alpha\nbeta");
    t.key("Ctrl+C"); // no selection: copies the line
    t.set_caret(8);
    t.key("Ctrl+V"); // whole line pasted above the caret line
    assert_eq!(t.text(), "alpha\nalpha\nbeta");
    t.with(|a| {
        a.doc_mut().editor.set_selections(vec![Selection::new(0, 5)]);
    });
    t.key("Ctrl+X");
    assert_eq!(t.text(), "\nalpha\nbeta");
    assert_eq!(lightpad::platform::clipboard_get(t.hwnd).as_deref(), Some("alpha"));
    t.key("Ctrl+V");
    assert_eq!(t.text(), "alpha\nalpha\nbeta");
}

#[test]
fn find_next_previous_and_counter() {
    let t = TestApp::new();
    t.set_text("cat dog cat bird cat");
    t.key("Ctrl+F");
    t.with(|a| assert!(a.find.open));
    t.type_text("cat");
    t.key("Enter");
    t.with(|a| {
        assert_eq!(a.doc().editor.primary(), Selection::new(8, 11));
        a.refresh_matches();
        assert_eq!(a.find.matches.len(), 3);
        assert_eq!(a.match_counter(), "2 of 3");
    });
    t.key("Shift+Enter");
    t.with(|a| assert_eq!(a.doc().editor.primary(), Selection::new(0, 3)));
    t.key("Escape");
    t.with(|a| assert!(!a.find.open));
}

#[test]
fn replace_all_with_regex_groups_is_one_undo() {
    let t = TestApp::new();
    t.set_text("a=1, b=2");
    t.key("Ctrl+H");
    t.with(|a| {
        a.find.regex = true;
        a.find.find.set_text(r"(\w)=(\d)");
        a.find.repl.set_text("$2:$1");
        a.replace_all();
    });
    assert_eq!(t.text(), "1:a, 2:b");
    t.key("Escape");
    t.key("Ctrl+Z");
    assert_eq!(t.text(), "a=1, b=2");
}

#[test]
fn invalid_regex_shows_a_friendly_error() {
    let t = TestApp::new();
    t.set_text("x");
    t.exec(Command::Find);
    t.with(|a| {
        a.find.regex = true;
        a.find.find.set_text("(");
        a.find.matches_valid = false;
        a.refresh_matches();
        assert!(a.find.error.is_some());
        assert!(a.match_counter().starts_with("Invalid regular expression"), "{}", a.match_counter());
    });
}

#[test]
fn find_in_all_tabs_moves_between_tabs_and_replaces_everywhere() {
    let t = TestApp::new();
    t.set_text("nothing here");
    t.exec(Command::NewTab);
    t.set_text("x needle y");
    t.exec(Command::NewTab);
    t.set_text("needle needle");
    t.with(|a| a.activate(0));
    t.exec(Command::FindInTabs);
    t.with(|a| {
        a.find.find.set_text("needle");
        a.find_next(true);
        assert_eq!(a.docs.active(), 1);
        assert_eq!(a.doc().editor.primary(), Selection::new(2, 8));
        a.find.repl.set_text("pin");
        a.replace_all();
        assert_eq!(a.docs.as_slice()[1].editor.text(), "x pin y");
        assert_eq!(a.docs.as_slice()[2].editor.text(), "pin pin");
    });
}

#[test]
fn go_to_line_and_column() {
    let t = TestApp::new();
    t.set_text("a\nbb\nccc\ndddd");
    t.key("Ctrl+G");
    t.with(|a| assert!(a.find.goto.is_some()));
    t.key("Ctrl+A");
    t.type_text("3:2");
    t.key("Enter");
    assert_eq!(t.caret(), 6);
    t.with(|a| assert!(a.find.goto.is_none()));
}

#[test]
fn word_wrap_and_long_lines_render() {
    let t = TestApp::new();
    let long: String = "word ".repeat(2000); // 10 000 chars: long-line grid mode
    t.set_text(&format!("short\n{long}\nend"));
    t.exec(Command::WordWrap);
    t.with(|a| {
        assert!(a.doc().word_wrap);
        a.render();
        let p = a.view.placed_line(1).expect("line 1 placed");
        assert!(p.entry.long);
        assert!(p.entry.rows > 10);
    });
    t.key("Ctrl+End");
    t.with(|a| {
        a.render();
        // The caret line is visible after moving to the end.
        assert!(a.view.placed_line(2).is_some());
        assert!(!a.caret_rects.is_empty());
    });
}

#[test]
fn zoom_changes_font_size() {
    let t = TestApp::new();
    let h0 = t.with(|a| a.fonts.m.line_h);
    t.key("Ctrl+=");
    t.key("Ctrl+=");
    let h1 = t.with(|a| a.fonts.m.line_h);
    assert!(h1 > h0);
    t.key("Ctrl+0");
    assert_eq!(t.with(|a| a.fonts.m.line_h), h0);
}

#[test]
fn renders_theme_colours() {
    let t = TestApp::with_settings(Some(r#"{ "theme": "dark" }"#));
    let bg = t.with(|a| a.pal.bg);
    let (x, y) = t.with(|a| {
        a.render();
        (a.geom.text.r - 30.0, a.geom.text.b - 10.0)
    });
    assert_eq!(t.pixel(x, y), Some(bg));
    t.exec(Command::ThemeLight);
    let bg2 = t.with(|a| a.pal.bg);
    assert_ne!(bg, bg2);
    assert_eq!(t.pixel(x, y), Some(bg2));
}

#[test]
fn mouse_click_double_click_and_drag_select() {
    let t = TestApp::new();
    t.set_text("hello world\nsecond line");
    let (x0, y0, cw, lh) = t.with(|a| {
        a.render();
        (a.geom.text.l + lightpad::app::paint::TEXT_PAD, a.geom.text.t, a.fonts.m.char_w, a.fonts.m.line_h)
    });
    use lightpad::app::input::Button;
    t.with(|a| {
        a.on_mouse_down(Button::Left, x0 + cw * 7.2, y0 + lh * 0.5, false, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 7.2, y0 + lh * 0.5);
    });
    assert_eq!(t.caret(), 7);
    t.with(|a| {
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5, false, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5);
        a.on_mouse_down(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5, false, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5);
        assert_eq!(a.doc().editor.primary(), Selection::new(0, 5));
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0, y0 + lh * 0.5, false, false, false);
        a.on_mouse_move(x0 + cw * 3.0, y0 + lh * 1.5);
        a.on_mouse_up(Button::Left, x0 + cw * 3.0, y0 + lh * 1.5);
        assert_eq!(a.doc().editor.primary(), Selection::new(0, 15));
        // Ctrl+click adds a caret.
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0 + cw * 8.0, y0 + lh * 0.5, false, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 8.0, y0 + lh * 0.5);
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0 + cw * 2.0, y0 + lh * 1.5, true, false, false);
        a.on_mouse_up(Button::Left, x0 + cw * 2.0, y0 + lh * 1.5);
        assert_eq!(a.doc().editor.selections().len(), 2);
    });
}

#[test]
fn tab_bar_click_close_and_reorder() {
    let t = TestApp::new();
    t.exec(Command::NewTab);
    t.exec(Command::NewTab);
    assert_eq!(t.titles(), vec!["Untitled 1", "Untitled 2", "Untitled 3"]);
    use lightpad::app::input::Button;
    t.with(|a| {
        a.render();
        let s0 = a.geom.tabs[0];
        let y = a.geom.tab_bar.t + 16.0;
        a.on_mouse_down(Button::Left, s0.x + 10.0, y, false, false, false);
        assert_eq!(a.docs.active(), 0);
        // Drag the first tab to the end.
        let last = a.geom.tabs[2];
        a.on_mouse_move(last.x + last.w - 5.0, y);
        a.on_mouse_up(Button::Left, last.x + last.w - 5.0, y);
        assert_eq!(a.doc().title(), "Untitled 1");
        assert_eq!(a.docs.active(), 2);
        a.render();
        let c = a.geom.tab_close[0];
        a.on_mouse_down(Button::Left, c.l + 5.0, c.t + 5.0, false, false, false);
        assert_eq!(a.docs.len(), 2);
    });
}

#[test]
fn context_menu_uses_the_popup_queue() {
    let t = TestApp::new();
    t.set_text("abc");
    t.with(|a| a.doc_mut().editor.select_all());
    testkit::expect(Prompt::Popup("UPPER CASE".into()));
    use lightpad::app::input::Button;
    t.with(|a| {
        a.render();
        let (x, y) = (a.geom.text.l + 10.0, a.geom.text.t + 5.0);
        a.on_mouse_down(Button::Right, x, y, false, false, false);
    });
    assert_eq!(t.text(), "ABC");
    assert_eq!(testkit::pending(), 0);
}

#[test]
fn closing_a_dirty_tab_without_history_asks() {
    let t = TestApp::with_settings(Some(r#"{ "remember_closed_tabs": false }"#));
    t.type_text("unsaved");
    testkit::expect(Prompt::Message(Answer::Cancel));
    t.exec(Command::CloseTab);
    assert_eq!(t.text(), "unsaved");
    testkit::expect(Prompt::Message(Answer::No));
    t.exec(Command::CloseTab);
    assert_eq!(t.text(), "");
}

#[test]
fn partial_row_repaints_match_full_frames() {
    let t = TestApp::new();
    let body: String = (0..300).map(|n| format!("fn line_{n}(x: u32) -> u32 {{ x * {n} }} // comment 😀\n")).collect();
    t.set_text(&body);
    t.with(|a| a.set_language(Some(lightpad::syntax::Lang::Rust)));
    t.frame_pixels();
    type Step<'a> = (&'a str, Box<dyn Fn(&TestApp)>);
    let steps: Vec<Step> = vec![
        ("typing", Box::new(|t: &TestApp| t.type_text("let v = 1;"))),
        (
            "enter",
            Box::new(|t: &TestApp| {
                t.key("Enter");
            }),
        ),
        (
            "backspace",
            Box::new(|t: &TestApp| {
                t.key("Backspace");
            }),
        ),
        (
            "caret down",
            Box::new(|t: &TestApp| {
                t.key("Down");
                t.key("Down");
            }),
        ),
        (
            "shift select",
            Box::new(|t: &TestApp| {
                t.key("Shift+Down");
                t.key("Shift+End");
            }),
        ),
        (
            "collapse",
            Box::new(|t: &TestApp| {
                t.key("Left");
            }),
        ),
        (
            "block comment",
            Box::new(|t: &TestApp| {
                t.key("Ctrl+Home");
                t.type_text("/*");
            }),
        ),
        (
            "uncomment",
            Box::new(|t: &TestApp| {
                t.key("Backspace");
                t.key("Backspace");
            }),
        ),
        (
            "multi caret",
            Box::new(|t: &TestApp| {
                t.exec(Command::AddCaretBelow);
                t.exec(Command::AddCaretBelow);
                t.type_text("x");
            }),
        ),
        (
            "delete line",
            Box::new(|t: &TestApp| {
                t.key("Escape");
                t.key("Ctrl+Shift+K");
            }),
        ),
        (
            "scroll",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(7.0));
            }),
        ),
        (
            "scroll back",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(-3.0));
            }),
        ),
        (
            "page down",
            Box::new(|t: &TestApp| {
                t.key("PageDown");
            }),
        ),
        (
            "page up",
            Box::new(|t: &TestApp| {
                t.key("PageUp");
            }),
        ),
        (
            "fractional scroll",
            Box::new(|t: &TestApp| {
                t.with(|a| {
                    let s = a.doc().view.scroll_line;
                    a.set_scroll(s + 0.37);
                });
            }),
        ),
        (
            "whole scroll after fraction",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(2.0));
            }),
        ),
        (
            "caret below view",
            Box::new(|t: &TestApp| {
                for _ in 0..40 {
                    t.key("Down");
                }
            }),
        ),
        (
            "scroll to end",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(10_000.0));
            }),
        ),
        (
            "scroll from end",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(-4.0));
            }),
        ),
        (
            "find",
            Box::new(|t: &TestApp| {
                t.key("Ctrl+F");
                t.type_text("line_1");
            }),
        ),
        (
            "find next",
            Box::new(|t: &TestApp| {
                t.key("Enter");
            }),
        ),
        (
            "close find",
            Box::new(|t: &TestApp| {
                t.key("Escape");
            }),
        ),
        (
            "wrap",
            Box::new(|t: &TestApp| {
                t.exec(Command::WordWrap);
                t.type_text(&"wide ".repeat(60));
            }),
        ),
        (
            "wrapped scroll",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(3.0));
            }),
        ),
        (
            "wrapped scroll back",
            Box::new(|t: &TestApp| {
                t.with(|a| a.scroll_by_lines(-2.0));
            }),
        ),
        (
            "end",
            Box::new(|t: &TestApp| {
                t.key("Ctrl+End");
                t.key("Ctrl+Shift+Home");
            }),
        ),
        (
            "shrink",
            Box::new(|t: &TestApp| {
                t.key("Delete");
            }),
        ),
    ];
    for (name, step) in steps {
        step(&t);
        t.assert_frame_matches_full_repaint(name);
    }
}

#[test]
fn alt_drag_selects_a_column_and_types_on_every_line() {
    let t = TestApp::new();
    t.set_text("abcdef\nab\nabcdef\nabcdef");
    let (x0, y0, cw, lh) = t.with(|a| {
        a.render();
        (a.geom.text.l + lightpad::app::paint::TEXT_PAD, a.geom.text.t, a.fonts.m.char_w, a.fonts.m.line_h)
    });
    use lightpad::app::input::Button;
    t.with(|a| {
        a.on_mouse_down(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5, false, false, true);
        a.on_mouse_move(x0 + cw * 4.0, y0 + lh * 3.5);
        a.on_mouse_up(Button::Left, x0 + cw * 4.0, y0 + lh * 3.5);
        let sels = a.doc().editor.selections().to_vec();
        // Line 2 ("ab") is shorter than the column: its selection is clamped to its end.
        assert_eq!(sels, vec![Selection::new(1, 4), Selection::new(8, 9), Selection::new(11, 14), Selection::new(18, 21)]);
    });
    t.type_text("X");
    assert_eq!(t.text(), "aXef\naX\naXef\naXef");
    // Dragging upwards works too.
    t.with(|a| {
        a.mouse.last_click = None;
        a.on_mouse_down(Button::Left, x0 + cw * 2.0, y0 + lh * 2.5, false, false, true);
        a.on_mouse_move(x0 + cw * 1.0, y0 + lh * 0.5);
        a.on_mouse_up(Button::Left, x0 + cw * 1.0, y0 + lh * 0.5);
        assert_eq!(a.doc().editor.selections().len(), 3);
    });
}

/// Holds the clipboard open on another thread (as clipboard history or a clipboard manager
/// does) until dropped.
struct ClipboardHolder(Option<std::sync::mpsc::Sender<()>>, Option<std::thread::JoinHandle<()>>);
impl ClipboardHolder {
    fn new() -> Self {
        let (opened_tx, opened_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let h = std::thread::spawn(move || unsafe {
            use windows::Win32::System::DataExchange::*;
            OpenClipboard(None).expect("open clipboard");
            opened_tx.send(()).unwrap();
            let _ = done_rx.recv();
            let _ = CloseClipboard();
        });
        opened_rx.recv().unwrap();
        ClipboardHolder(Some(done_tx), Some(h))
    }
}
impl Drop for ClipboardHolder {
    fn drop(&mut self) {
        drop(self.0.take());
        let _ = self.1.take().unwrap().join();
    }
}

#[test]
fn busy_clipboard_is_reported_and_cut_keeps_the_text() {
    use std::sync::atomic::Ordering;
    let t = TestApp::new();
    let _g = ClipboardGuard(lightpad::platform::clipboard_get(t.hwnd), t.hwnd);
    let path = t.dir.join("p.txt");
    std::fs::write(&path, "alpha\nbeta").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&path)));
    let status = |t: &TestApp| t.with(|a| a.status_msg.clone());
    let tries = lightpad::platform::CLIPBOARD_TRIES.swap(3, Ordering::Relaxed);
    {
        let _held = ClipboardHolder::new();
        // Cut of a selection and of a whole line: nothing is removed.
        t.with(|a| a.doc_mut().editor.set_selections(vec![Selection::new(0, 5)]));
        t.key("Ctrl+X");
        assert_eq!(t.text(), "alpha\nbeta");
        assert_eq!(status(&t), lightpad::platform::CLIPBOARD_BUSY);
        t.set_caret(0);
        t.key("Ctrl+X");
        assert_eq!(t.text(), "alpha\nbeta");
        // Paste and Copy Path say so too.
        t.with(|a| a.status_msg.clear());
        t.key("Ctrl+V");
        assert_eq!(t.text(), "alpha\nbeta");
        assert_eq!(status(&t), lightpad::platform::CLIPBOARD_BUSY);
        t.with(|a| a.status_msg.clear());
        t.exec(Command::CopyPath);
        assert_eq!(status(&t), lightpad::platform::CLIPBOARD_BUSY);
        // The find field keeps its text as well.
        t.exec(Command::Find);
        t.type_text("needle");
        t.key("Ctrl+A");
        t.key("Ctrl+X");
        t.with(|a| assert_eq!(a.find.find.text(), "needle"));
        t.key("Escape");
    }
    lightpad::platform::CLIPBOARD_TRIES.store(tries, Ordering::Relaxed);
    // Free again: Cut works.
    t.set_caret(0);
    t.key("Ctrl+X");
    assert_eq!(t.text(), "beta");
    assert!(lightpad::platform::clipboard_get(t.hwnd).unwrap().starts_with("alpha"));
}

#[test]
fn unsaved_tab_shows_a_round_dot() {
    let t = TestApp::new();
    t.type_text("unsaved");
    let (cr, fg) = t.with(|a| {
        a.render();
        (a.geom.tab_close[0], a.pal.tab_fg)
    });
    let (cx, cy) = (cr.l + cr.w() / 2.0, cr.t + cr.h() / 2.0);
    let bg = t.pixel(cr.l + 1.0, cr.t + 1.0);
    // Filled in the middle, out to its radius on the axes...
    assert_eq!(t.pixel(cx, cy), Some(fg));
    assert_eq!(t.pixel(cx - 3.0, cy), Some(fg));
    assert_eq!(t.pixel(cx, cy + 2.0), Some(fg));
    // ...but not in the corners of its bounding square: a circle, not a square.
    for (dx, dy) in [(-4.0, -4.0), (3.5, -4.0), (-4.0, 3.5), (3.5, 3.5)] {
        assert_eq!(t.pixel(cx + dx, cy + dy), bg, "({dx}, {dy})");
    }
}
