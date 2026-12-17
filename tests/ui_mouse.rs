//! Mouse input over every area of the window: tabs, find bar, status bar, gutter, text, scroll
//! bars, preview, comparison; drags, auto-scroll and the wheel.

use lightpad::app::App;
use lightpad::app::compare::CompareButton;
use lightpad::app::find::FindButton;
use lightpad::app::input::{Area, Button};
use lightpad::app::logic::StatusKind;
use lightpad::shortcuts::Command;
use lightpad::syntax::Lang;
use lightpad::testkit::{self, Prompt, TestApp};
use lightpad::ui::gfx::RectF;

fn mid(r: RectF) -> (f32, f32) {
    ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0)
}

fn press(a: &mut App, b: Button, x: f32, y: f32) {
    a.on_mouse_down(b, x, y, false, false, false);
    a.on_mouse_up(b, x, y);
}

/// Lets a second click count as a new single click.
fn forget_click(a: &mut App) {
    a.mouse.last_click = None;
}

#[test]
fn tab_strip_clicks() {
    let t = TestApp::new();
    t.render();
    let n = t.tab_count();
    t.with(|a| {
        let (x, y) = mid(a.geom.new_tab);
        assert_eq!(a.area_at(x, y), Area::NewTab, "{:?}", a.geom.new_tab);
        press(a, Button::Left, x, y);
    });
    assert_eq!(t.tab_count(), n + 1);
    t.render();
    // A double click on the empty part of the strip opens a tab too.
    t.with(|a| {
        let x = a.geom.new_tab.r + 10.0;
        let y = (a.geom.tab_bar.t + a.geom.tab_bar.b) / 2.0;
        assert_eq!(a.area_at(x, y), Area::TabStrip);
        forget_click(a);
        press(a, Button::Left, x, y);
        press(a, Button::Left, x, y);
    });
    assert_eq!(t.tab_count(), n + 2);
    t.render();
    // Middle click closes a tab.
    t.with(|a| {
        let s = a.geom.tabs[0];
        press(a, Button::Middle, s.x + 10.0, a.geom.tab_bar.t + 8.0);
    });
    assert_eq!(t.tab_count(), n + 1);
    // Right click: the tab menu, with file items for a saved file.
    let p = t.dir.join("menu.txt");
    std::fs::write(&p, "x").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&p)));
    t.render();
    for _ in 0..2 {
        testkit::expect(Prompt::Popup(String::new()));
        t.with(|a| {
            let s = *a.geom.tabs.last().unwrap();
            press(a, Button::Right, s.x + 10.0, a.geom.tab_bar.t + 8.0);
        });
        assert_eq!(testkit::pending(), 0);
        t.with(|a| a.activate(0));
        t.render();
    }
    testkit::expect(Prompt::Popup("Copy Path".into()));
    t.with(|a| {
        let i = a.docs.len() - 1;
        let s = a.geom.tabs[i];
        press(a, Button::Right, s.x + 10.0, a.geom.tab_bar.t + 8.0);
    });
}

#[test]
fn find_bar_clicks() {
    let t = TestApp::new();
    t.set_text("one two one two");
    t.exec(Command::Replace);
    t.type_text("one");
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let at = |b: FindButton| hits.iter().find(|(_, x)| *x == b).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        // Every toggle, then back.
        for b in [FindButton::Case, FindButton::Word, FindButton::Regex, FindButton::AllTabs] {
            let (x, y) = at(b);
            assert_eq!(a.area_at(x, y), Area::Find(b));
            press(a, Button::Left, x, y);
            forget_click(a);
            press(a, Button::Left, x, y);
            forget_click(a);
        }
        for b in [FindButton::Next, FindButton::Prev] {
            let (x, y) = at(b);
            press(a, Button::Left, x, y);
            forget_click(a);
        }
        // Clicking a field places the caret; a double click selects all of it.
        let (fx, fy) = at(FindButton::FindField);
        press(a, Button::Left, fx - 20.0, fy);
        press(a, Button::Left, fx - 20.0, fy);
        forget_click(a);
        let (rx, ry) = at(FindButton::ReplaceField);
        press(a, Button::Left, rx, ry);
        forget_click(a);
    });
    t.with(|a| {
        assert_eq!(a.focus, lightpad::app::Focus::Replace);
        a.find.find.set_text("one");
        a.find.repl.set_text("1");
    });
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let at = |b: FindButton| hits.iter().find(|(_, x)| *x == b).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        let (x, y) = at(FindButton::ReplaceOne);
        press(a, Button::Left, x, y);
        forget_click(a);
        let (x, y) = at(FindButton::ReplaceAll);
        press(a, Button::Left, x, y);
        forget_click(a);
    });
    t.wait_work(10);
    assert_eq!(t.text(), "1 two 1 two");
    t.render();
    // The bar background, then a click in the text returns focus to the editor.
    t.with(|a| {
        let fb = a.geom.find_bar.unwrap();
        assert_eq!(a.area_at(fb.r - 2.0, fb.b - 2.0), Area::FindBar);
        press(a, Button::Left, fb.r - 2.0, fb.b - 2.0);
        forget_click(a);
        let (x, y) = mid(a.geom.text);
        press(a, Button::Left, x, y);
        assert_eq!(a.focus, lightpad::app::Focus::Editor);
    });
    // Toggle the replace row and close the bar.
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let at = |b: FindButton| hits.iter().find(|(_, x)| *x == b).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        let (x, y) = at(FindButton::ToggleReplace);
        press(a, Button::Left, x, y);
        forget_click(a);
    });
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let at = |b: FindButton| hits.iter().find(|(_, x)| *x == b).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        let (x, y) = at(FindButton::Close);
        press(a, Button::Left, x, y);
        assert!(a.geom.find_bar.is_none() || a.find.bar_height() == 0.0);
    });
}

#[test]
fn go_to_line_field_clicks() {
    let t = TestApp::new();
    t.set_text("a\nb\nc");
    t.exec(Command::GoToLine);
    t.type_text("2");
    t.render();
    let hits: Vec<(RectF, FindButton)> = t.with(|a| a.find.hits.clone());
    let (x, y) = hits.iter().find(|(_, b)| *b == FindButton::GotoField).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        press(a, Button::Left, x, y);
        // A click in the text closes it.
        forget_click(a);
        let (tx, ty) = mid(a.geom.text);
        press(a, Button::Left, tx, ty);
        assert!(a.find.goto.is_none());
    });
}

#[test]
fn status_bar_clicks() {
    let t = TestApp::new();
    t.set_text("text");
    t.render();
    let hits: Vec<(RectF, StatusKind)> = t.with(|a| a.geom.status_hits.clone());
    let at = |k: StatusKind| hits.iter().find(|(_, x)| *x == k).map(|(r, _)| mid(*r));
    for k in [StatusKind::Indent, StatusKind::Encoding, StatusKind::LineEnding, StatusKind::Language] {
        let (x, y) = at(k).unwrap_or_else(|| panic!("no {k:?} in {hits:?}"));
        testkit::expect(Prompt::Popup(String::new()));
        t.with(|a| {
            assert_eq!(a.area_at(x, y), Area::Status(k));
            press(a, Button::Left, x, y);
            forget_click(a);
        });
        assert_eq!(testkit::pending(), 0, "{k:?}");
    }
    // Choosing from the encoding menu.
    testkit::expect(Prompt::Popup("UTF-16 LE".into()));
    let (x, y) = at(StatusKind::Encoding).unwrap();
    t.with(|a| {
        press(a, Button::Left, x, y);
        forget_click(a);
    });
    let wrap = t.with(|a| a.doc().word_wrap);
    let (x, y) = at(StatusKind::Wrap).unwrap();
    t.with(|a| {
        press(a, Button::Left, x, y);
        forget_click(a);
    });
    assert_eq!(t.with(|a| a.doc().word_wrap), !wrap);
    let (x, y) = at(StatusKind::Position).unwrap();
    t.with(|a| {
        press(a, Button::Left, x, y);
        forget_click(a);
        assert!(a.find.goto.is_some());
    });
    // Other parts of the bar do nothing.
    t.render();
    t.with(|a| {
        let s = a.geom.status.unwrap();
        let hits = a.geom.status_hits.clone();
        for (r, k) in hits {
            if !matches!(k, StatusKind::Indent | StatusKind::Encoding | StatusKind::LineEnding | StatusKind::Language | StatusKind::Wrap | StatusKind::Position) {
                let (x, y) = mid(r);
                press(a, Button::Left, x, y);
                forget_click(a);
            }
        }
        let x = (s.l + 1.0..s.r).step_by_f32(4.0).into_iter().find(|&x| a.area_at(x, s.t + 2.0) == Area::StatusBar);
        if let Some(x) = x {
            press(a, Button::Left, x, s.t + 2.0);
        }
    });
}

trait StepF32 {
    fn step_by_f32(self, s: f32) -> Vec<f32>;
}
impl StepF32 for std::ops::Range<f32> {
    fn step_by_f32(self, s: f32) -> Vec<f32> {
        let mut v = Vec::new();
        let mut x = self.start;
        while x < self.end {
            v.push(x);
            x += s;
        }
        v
    }
}

#[test]
fn gutter_text_and_selection_clicks() {
    let t = TestApp::new();
    t.set_text("first line\nsecond line\nthird line\n");
    t.render();
    t.with(|a| {
        let g = a.geom.gutter;
        let lh = a.fonts.m.line_h;
        let gy = a.geom.text.t + lh * 1.5;
        assert_eq!(a.area_at(g.l + 2.0, gy), Area::Gutter);
        press(a, Button::Left, g.l + 2.0, gy);
        assert_eq!(a.doc().editor.selected_text("\n"), "second line\n");
        // Shift: extend by whole lines, down and up.
        forget_click(a);
        a.on_mouse_down(Button::Left, g.l + 2.0, a.geom.text.t + lh * 2.5, false, true, false);
        a.on_mouse_up(Button::Left, g.l + 2.0, a.geom.text.t + lh * 2.5);
        assert_eq!(a.doc().editor.selected_text("\n"), "second line\nthird line\n");
        forget_click(a);
        a.on_mouse_down(Button::Left, g.l + 2.0, a.geom.text.t + lh * 0.5, false, true, false);
        a.on_mouse_up(Button::Left, g.l + 2.0, a.geom.text.t + lh * 0.5);
        assert!(a.doc().editor.selected_text("\n").starts_with("first line"));

        // Text: click, shift+click, ctrl+click adds a caret and ctrl+click on it removes it.
        let x0 = a.geom.text.l + 30.0;
        forget_click(a);
        press(a, Button::Left, x0, a.geom.text.t + lh * 0.5);
        forget_click(a);
        a.on_mouse_down(Button::Left, x0, a.geom.text.t + lh * 1.5, false, true, false);
        a.on_mouse_up(Button::Left, x0, a.geom.text.t + lh * 1.5);
        assert!(a.doc().editor.has_selection());
        forget_click(a);
        press(a, Button::Left, x0, a.geom.text.t + lh * 0.5);
        forget_click(a);
        a.on_mouse_down(Button::Left, x0, a.geom.text.t + lh * 1.5, true, false, false);
        a.on_mouse_up(Button::Left, x0, a.geom.text.t + lh * 1.5);
        assert_eq!(a.doc().editor.selections().len(), 2);
        forget_click(a);
        a.on_mouse_down(Button::Left, x0, a.geom.text.t + lh * 1.5, true, false, false);
        a.on_mouse_up(Button::Left, x0, a.geom.text.t + lh * 1.5);
        assert_eq!(a.doc().editor.selections().len(), 1);

        // Below the last line: the end of the document.
        forget_click(a);
        press(a, Button::Left, x0 + 500.0, a.geom.text.b - 5.0);
        assert_eq!(a.doc().editor.primary().head, a.doc().editor.len_chars());

        // Double click then drag selects by words; triple click by lines.
        forget_click(a);
        let y = a.geom.text.t + lh * 0.5;
        a.on_mouse_down(Button::Left, x0, y, false, false, false);
        a.on_mouse_up(Button::Left, x0, y);
        a.on_mouse_down(Button::Left, x0, y, false, false, false);
        a.on_mouse_move(x0, a.geom.text.t + lh * 1.5);
        a.on_mouse_move(a.geom.text.l + 1.0, y);
        a.on_mouse_up(Button::Left, a.geom.text.l + 1.0, y);
        a.on_mouse_down(Button::Left, x0, y, false, false, false);
        a.on_mouse_move(x0, a.geom.text.t + lh * 2.5);
        a.on_mouse_move(x0, y);
        a.on_mouse_up(Button::Left, x0, y);
        assert!(a.doc().editor.selected_text("\n").starts_with("first line"));

        // Right click inside the selection keeps it; outside moves the caret.
    });
    testkit::expect(Prompt::Popup(String::new()));
    testkit::expect(Prompt::Popup(String::new()));
    t.with(|a| {
        let lh = a.fonts.m.line_h;
        let x0 = a.geom.text.l + 30.0;
        a.on_mouse_down(Button::Right, x0, a.geom.text.t + lh * 0.5, false, false, false);
        assert!(a.doc().editor.has_selection());
        a.on_mouse_down(Button::Right, x0, a.geom.text.t + lh * 2.5, false, false, false);
        assert!(!a.doc().editor.has_selection());
    });
}

#[test]
fn cursor_shapes() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let t = TestApp::new();
    t.set_text("# Title\n\n[link](https://example.com)\n");
    t.with(|a| a.set_language(Some(Lang::Markdown)));
    t.exec(Command::MarkdownPreview);
    t.render();
    t.with(|a| {
        let (x, y) = mid(a.geom.text);
        assert_eq!(a.cursor_for(x, y), IDC_IBEAM);
        let g = a.geom.gutter;
        assert_eq!(a.cursor_for(g.l + 1.0, g.t + 5.0), IDC_ARROW);
        let d = a.geom.divider.unwrap();
        assert_eq!(a.cursor_for((d.l + d.r) / 2.0, d.t + 50.0), IDC_SIZEWE);
        let (sx, sy) = mid(a.geom.status_hits[0].0);
        assert_eq!(a.cursor_for(sx, sy), IDC_HAND);
        let p = a.geom.preview.unwrap();
        let (lr, _) = a.preview.links[0].clone();
        assert_eq!(a.cursor_for(p.l + (lr.l + lr.r) / 2.0, p.t + (lr.t + lr.b) / 2.0 - a.preview.scroll), IDC_HAND);
        assert_eq!(a.cursor_for(p.r - 5.0, p.b - 5.0), IDC_ARROW);
        a.mouse.selecting = true;
        assert_eq!(a.cursor_for(1.0, 1.0), IDC_IBEAM);
        a.mouse.selecting = false;
        a.mouse.dragging_divider = true;
        assert_eq!(a.cursor_for(1.0, 1.0), IDC_SIZEWE);
        a.mouse.dragging_divider = false;
        assert_eq!(a.area_at(-5.0, -5.0), Area::None);
    });
}

#[test]
fn preview_links_open_files_next_to_the_document() {
    let t = TestApp::new();
    let other = t.dir.join("other.md");
    std::fs::write(&other, "# Other").unwrap();
    let doc = t.dir.join("doc.md");
    std::fs::write(&doc, "[other](other.md#top)\n\n[anchor](#here)\n\n[missing](missing.md)\n").unwrap();
    t.with(|a| a.open_paths(std::slice::from_ref(&doc)));
    // A Markdown file opens with its preview.
    t.with(|a| assert!(a.preview_visible()));
    t.render();
    let links: Vec<(RectF, String)> = t.with(|a| a.preview.links.clone());
    assert_eq!(links.len(), 3, "{links:?}");
    for (r, _) in links.iter().rev() {
        t.with(|a| {
            let p = a.geom.preview.unwrap();
            let (x, y) = (p.l + (r.l + r.r) / 2.0, p.t + (r.t + r.b) / 2.0 - a.preview.scroll);
            assert!(matches!(a.area_at(x, y), Area::PreviewLink(_)));
            forget_click(a);
            press(a, Button::Left, x, y);
        });
    }
    assert!(t.titles().iter().any(|x| x.contains("other.md")), "{:?}", t.titles());
}

#[test]
fn scroll_bar_clicks_and_drags() {
    let t = TestApp::with_settings(Some(r#"{"word_wrap": false}"#));
    let long = "x".repeat(600);
    t.set_text(&format!("{long}\n{}", "line\n".repeat(500)));
    t.with(|a| a.doc_mut().word_wrap = false);
    t.render();
    t.with(|a| {
        let v = a.geom.vscroll;
        // Below the thumb: a page down; on the thumb: drag.
        assert_eq!(a.area_at(v.l + 2.0, v.b - 5.0), Area::VScroll);
        press(a, Button::Left, v.l + 2.0, v.b - 5.0);
        assert!(a.doc().view.scroll_line > 0.0);
        forget_click(a);
        press(a, Button::Left, v.l + 2.0, v.t + 2.0);
        forget_click(a);
    });
    t.render();
    t.with(|a| {
        let v = a.geom.vscroll;
        let s = a.doc().view.scroll_line;
        let mut ty = v.t + 1.0;
        while ty < v.b && !matches!(a.area_at(v.l + 2.0, ty), Area::VScroll) {
            ty += 1.0;
        }
        a.on_mouse_down(Button::Left, v.l + 2.0, v.t + 3.0, false, false, false);
        a.on_mouse_move(v.l + 2.0, v.t + 200.0);
        a.on_mouse_up(Button::Left, v.l + 2.0, v.t + 200.0);
        assert!(a.doc().view.scroll_line >= s);
        forget_click(a);

        let h = a.geom.hscroll.expect("horizontal scroll bar");
        assert_eq!(a.area_at(h.r - 5.0, h.t + 2.0), Area::HScroll);
        press(a, Button::Left, h.r - 5.0, h.t + 2.0);
        assert!(a.doc().view.scroll_x > 0.0);
        forget_click(a);
        press(a, Button::Left, h.l + 2.0, h.t + 2.0);
        forget_click(a);
    });
    t.render();
    t.with(|a| {
        let h = a.geom.hscroll.unwrap();
        a.on_mouse_down(Button::Left, h.l + 3.0, h.t + 2.0, false, false, false);
        a.on_mouse_move(h.l + 300.0, h.t + 2.0);
        a.on_mouse_up(Button::Left, h.l + 300.0, h.t + 2.0);
        assert!(a.doc().view.scroll_x > 0.0);
    });
}

#[test]
fn auto_scroll_while_selecting_outside_the_text() {
    let t = TestApp::with_settings(Some(r#"{"word_wrap": false}"#));
    t.set_text(&format!("{}\n{}", "y".repeat(500), "line\n".repeat(300)));
    t.with(|a| a.doc_mut().word_wrap = false);
    t.render();
    t.with(|a| {
        let r = a.geom.text;
        let (x, y) = mid(r);
        a.on_mouse_down(Button::Left, x, r.t + 5.0, false, false, false);
        a.on_mouse_move(r.r + 40.0, r.t + 5.0);
        a.on_autoscroll();
        assert!(a.doc().view.scroll_x > 0.0);
        a.mouse.pos = (x, r.b + 40.0);
        a.on_autoscroll();
        assert!(a.doc().view.scroll_line > 0.0);
        a.mouse.pos = (r.l - 40.0, r.t - 40.0);
        a.on_autoscroll();
        // Back inside: the timer stops.
        a.mouse.pos = (x, y);
        a.on_autoscroll();
        // The wheel while selecting extends the selection.
        a.on_wheel(-120, false, false, false, x, y);
        a.on_mouse_up(Button::Left, x, y);
    });
}

#[test]
fn wheel_zoom_preview_and_compare() {
    let t = TestApp::new();
    t.set_text("# Title\n\ntext\n");
    t.with(|a| a.set_language(Some(Lang::Markdown)));
    t.exec(Command::MarkdownPreview);
    t.render();
    t.with(|a| {
        let (x, y) = mid(a.geom.text);
        a.on_wheel(120, false, true, false, x, y);
        assert_eq!(a.zoom, 1.0);
        a.on_wheel(-120, false, true, false, x, y);
        assert_eq!(a.zoom, 0.0);
        let (px, py) = mid(a.geom.preview.unwrap());
        a.preview.scroll = 100.0;
        a.on_wheel(120, false, false, false, px, py);
        assert!(a.preview.scroll < 100.0);
    });
    t.exec(Command::MarkdownPreview);
    // Comparison: vertical and horizontal wheel.
    t.with(|a| {
        use lightpad::editor::Selection;
        a.doc_mut().editor.set_selections(vec![Selection::new(0, 7), Selection::new(9, 13)]);
    });
    testkit::expect(Prompt::Popup("Compare the Two Selections".into()));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.render();
    t.with(|a| {
        let (x, y) = mid(a.geom.content);
        a.on_wheel(-120, false, false, false, x, y);
        a.on_wheel(120, true, false, false, x, y);
        a.on_wheel(120, false, false, true, x, y);
        assert!(a.compare.as_ref().unwrap().scroll_x > 0.0);
    });
}

#[test]
fn compare_view_clicks_and_keys() {
    let t = TestApp::new();
    let f = t.dir.join("other.txt");
    let left: String = (0..200).map(|i| format!("line {i}\n")).collect();
    let right = left.replace("line 50\n", "changed 50\n").replace("line 150\n", "changed 150\n");
    std::fs::write(&f, right).unwrap();
    t.set_text(&left);
    testkit::expect(Prompt::Popup("Compare with File...".into()));
    testkit::expect(Prompt::Open(vec![f]));
    t.exec(Command::Compare);
    t.wait_work(10);
    t.render();
    let hits: Vec<(RectF, CompareButton)> = t.with(|a| a.compare.as_ref().unwrap().hits.clone());
    for b in [CompareButton::Next, CompareButton::Prev, CompareButton::IgnoreCase, CompareButton::IgnoreWs, CompareButton::Refresh] {
        let (x, y) = hits.iter().find(|(_, k)| *k == b).map(|(r, _)| mid(*r)).unwrap_or_else(|| panic!("no {b:?}"));
        t.with(|a| {
            assert_eq!(a.area_at(x, y), Area::CompareButton(b));
            forget_click(a);
            press(a, Button::Left, x, y);
        });
        t.wait_work(10);
        t.render();
    }
    // The scroll strip on the right: click and drag.
    t.with(|a| {
        let c = a.geom.content;
        let x = c.r - 3.0;
        assert_eq!(a.area_at(x, c.b - 20.0), Area::CompareScroll);
        forget_click(a);
        a.on_mouse_down(Button::Left, x, c.b - 20.0, false, false, false);
        a.on_mouse_move(x, c.t + 60.0);
        a.on_mouse_up(Button::Left, x, c.t + 60.0);
        let (mx, my) = mid(c);
        assert_eq!(a.area_at(mx, my), Area::Compare);
        press(a, Button::Left, mx, my);
    });
    for k in ["Down", "Up", "PageDown", "PageUp", "Ctrl+End", "Ctrl+Home", "Ctrl+Shift+F24"] {
        t.key(k);
    }
    t.with(|a| assert_eq!(a.compare.as_ref().unwrap().scroll, 0.0));
    let (x, y) = hits.iter().find(|(_, k)| *k == CompareButton::Close).map(|(r, _)| mid(*r)).unwrap();
    t.with(|a| {
        forget_click(a);
        press(a, Button::Left, x, y);
        assert!(a.compare.is_none());
    });
}

#[test]
fn markdown_preview_button_in_the_tab_bar() {
    let t = TestApp::new();
    t.set_text("# Title\n\nSome text.\n");
    // Not Markdown: no button.
    t.render();
    t.with(|a| assert!(a.geom.preview_button.is_none()));
    t.with(|a| a.set_language(Some(Lang::Markdown)));
    t.render();
    let pb = t.with(|a| {
        let pb = a.geom.preview_button.expect("button for Markdown");
        assert!(pb.r <= a.geom.tab_bar.r && pb.l > a.geom.new_tab.r);
        assert!(!a.preview_visible());
        pb
    });
    let (x, y) = mid(pb);
    t.with(|a| {
        assert_eq!(a.area_at(x, y), Area::PreviewButton);
        a.on_mouse_move(x, y);
        assert!(a.mouse.hover_preview_button);
        press(a, Button::Left, x, y);
        assert!(a.preview_visible());
    });
    t.render();
    if let Some(dir) = std::env::var_os("LIGHTPAD_FRAME_DUMP") {
        t.save_frame(&std::path::PathBuf::from(dir).join("preview-button.bmp"));
    }
    t.with(|a| {
        // Still at the right end with the preview open; a second click hides it.
        assert_eq!(a.geom.preview_button, Some(pb));
        a.on_mouse_leave();
        assert!(!a.mouse.hover_preview_button);
        press(a, Button::Left, x, y);
        assert!(!a.preview_visible());
        a.new_tab();
        // For the frame dump: the mouse on the new tab's close button.
        let act = a.docs.active();
        a.mouse.hover_tab = Some(act);
        a.mouse.hover_close = Some(act);
    });
    if let Some(dir) = std::env::var_os("LIGHTPAD_FRAME_DUMP") {
        t.save_frame(&std::path::PathBuf::from(dir).join("tab-close.bmp"));
    }
}
