//! Mouse button presses on every area, and clicks in the find bar fields.

use super::{Area, Button, SelectMode};
use crate::app::find::FindButton;
use crate::app::paint::TEXT_PAD;
use crate::app::{App, Focus};
use crate::editor::movement;
use crate::editor::{Editor, Selection};
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// A press in the text area or gutter: where, how many clicks in a row, and the modifiers.
#[derive(Clone, Copy)]
struct Click {
    x: f32,
    y: f32,
    count: u32,
    ctrl: bool,
    shift: bool,
    alt: bool,
}

impl App {
    pub fn on_mouse_down(&mut self, b: Button, x: f32, y: f32, ctrl: bool, shift: bool, alt: bool) {
        self.clear_hover_tip();
        let count = self.register_click(b, x, y);
        let area = self.area_at(x, y);
        if self.shortcuts_editor_takes_click(area, b, count) {
            return;
        }
        self.return_focus_to_editor(area, b);
        let click = Click { x, y, count, ctrl, shift, alt };
        match (b, area) {
            (Button::Left, Area::Tab(i)) => self.press_tab(i, x),
            (Button::Middle, Area::Tab(i) | Area::TabClose(i)) | (Button::Left, Area::TabClose(i)) => {
                self.close_tab(i);
            }
            (Button::Left, Area::NewTab) => {
                self.new_tab();
            }
            (Button::Left, Area::TabStrip) if count == 2 => {
                self.new_tab();
            }
            (Button::Left, Area::PreviewButton) => self.toggle_preview(),
            (Button::Right, Area::Tab(i)) => self.tab_context_menu(i),
            (Button::Left, Area::Find(fb)) => self.press_find_bar(fb, x, count),
            (Button::Left, Area::Status(k)) => self.status_click(k),
            (Button::Left, Area::CompareButton(cb)) => self.compare_button(cb),
            (Button::Left, Area::CompareScroll) => self.press_compare_scroll(y),
            (Button::Left, Area::Divider) => self.press_divider(),
            (Button::Left, Area::PreviewLink(i)) => self.open_preview_link(i),
            (Button::Left, Area::VScroll) => self.press_vscroll(x, y),
            (Button::Left, Area::HScroll) => self.press_hscroll(x, y),
            (Button::Left, Area::Gutter) => self.press_gutter(click),
            (Button::Left, Area::Text) => self.press_text(click),
            (Button::Right, Area::Text) => self.right_click_text(x, y),
            _ => {}
        }
    }

    /// Records a left click and returns its count in a row: 1, 2 (double) or 3 (triple).
    fn register_click(&mut self, b: Button, x: f32, y: f32) -> u32 {
        let count = match self.mouse.last_click {
            Some((t, lx, ly, n)) if b == Button::Left && is_repeat_click(t, x - lx, y - ly) => n % 3 + 1,
            _ => 1,
        };
        if b == Button::Left {
            self.mouse.last_click = Some((Instant::now(), x, y, count));
        }
        count
    }

    /// While the shortcuts editor is open, clicks inside go to it and clicks elsewhere close it.
    /// Returns true when the click was used by it.
    fn shortcuts_editor_takes_click(&mut self, area: Area, b: Button, count: u32) -> bool {
        if self.keys.is_none() {
            return false;
        }
        if let Area::Keys(hit) = area {
            self.keys_mouse_down(hit, b == Button::Left && count == 2);
            return true;
        }
        self.close_shortcuts();
        false
    }

    /// A left click outside a bar field gives the focus back to the editor (clicks in the
    /// focused preview keep it there).
    fn return_focus_to_editor(&mut self, area: Area, b: Button) {
        let in_bar = matches!(area, Area::Find(_) | Area::FindBar);
        let in_focused_preview = self.focus == Focus::Preview && matches!(area, Area::Preview | Area::PreviewLink(_));
        if b != Button::Left || in_bar || in_focused_preview || self.focus == Focus::Editor {
            return;
        }
        self.find.goto = None;
        self.focus = Focus::Editor;
        self.invalidate();
    }

    fn press_tab(&mut self, i: usize, x: f32) {
        self.activate(i);
        self.mouse.drag_tab = Some((i, x, false));
        self.capture();
    }

    fn press_find_bar(&mut self, fb: FindButton, x: f32, count: u32) {
        self.find_button(fb);
        if matches!(fb, FindButton::FindField | FindButton::ReplaceField | FindButton::GotoField) {
            self.click_field(fb, x, count);
        }
    }

    fn press_compare_scroll(&mut self, y: f32) {
        self.mouse.dragging_compare_scroll = true;
        self.capture();
        self.compare_scroll_to_y(y);
    }

    fn press_divider(&mut self) {
        self.mouse.dragging_divider = true;
        self.capture();
        self.invalidate();
    }

    /// On the thumb: starts dragging it. On the track: scrolls one page towards the click.
    fn press_vscroll(&mut self, x: f32, y: f32) {
        let scroll = self.doc().view.scroll_line;
        let thumb = Self::vthumb(self.geom.vscroll, scroll, self.max_scroll(), self.visible_lines() as f64);
        if thumb.contains(x, y) {
            self.mouse.dragging_vscroll = Some(y - thumb.t);
            self.capture();
            return;
        }
        let page = (self.visible_lines() as f64 - 1.0).max(1.0);
        self.set_scroll(if y < thumb.t { scroll - page } else { scroll + page });
    }

    /// On the thumb: starts dragging it. On the track: scrolls one page towards the click.
    fn press_hscroll(&mut self, x: f32, y: f32) {
        let Some(track) = self.geom.hscroll else { return };
        let scroll_x = self.doc().view.scroll_x;
        let content = self.view.max_width + TEXT_PAD * 2.0 + self.look.fonts.m.char_w * 4.0;
        let thumb = Self::hthumb(track, scroll_x, content, self.geom.text.w());
        if thumb.contains(x, y) {
            self.mouse.dragging_hscroll = Some(x - thumb.l);
            self.capture();
            return;
        }
        let page = self.geom.text.w() * 0.8;
        self.set_scroll_x(if x < thumb.l { scroll_x - page } else { scroll_x + page });
    }

    /// Selects the whole line beside the gutter (Shift extends the selection by lines).
    fn press_gutter(&mut self, click: Click) {
        let pos = self.pos_at_point(self.geom.text.l + 1.0, click.y);
        let editor = &self.doc().editor;
        let (start, end) = full_line_at(editor, pos);
        let sel = if click.shift { extend_by_lines(editor.primary().anchor, start, end) } else { Selection::new(start, end) };
        self.doc_mut().editor.set_selections(vec![sel]);
        self.mouse.select_mode = SelectMode::Line;
        self.mouse.select_origin = (start, end);
        self.mouse.drag_sel = 0;
        self.start_selecting();
        self.after_move();
    }

    /// Places the caret or selects a word or line (by click count); Alt starts a column
    /// selection, Ctrl adds or removes a caret, Shift extends the primary selection.
    fn press_text(&mut self, click: Click) {
        let pos = self.pos_at_point(click.x, click.y);
        let unit = selection_unit_at(&self.doc().editor, pos, click.count);
        self.mouse.select_mode = select_mode_for(click.count);
        self.mouse.select_origin = unit;
        if click.alt && click.count == 1 && !self.wrap_on() {
            self.start_column_selection(pos, click.x);
        } else if click.ctrl {
            if self.toggle_extra_caret(pos, unit, click.count) {
                return;
            }
        } else if click.shift && click.count == 1 {
            let anchor = self.doc().editor.primary().anchor;
            self.select_only(Selection::new(anchor, pos));
        } else {
            self.select_only(Selection::new(unit.0, unit.1));
        }
        self.start_selecting();
        self.goal_cols = None;
        self.after_move();
    }

    fn start_column_selection(&mut self, pos: usize, x: f32) {
        let line = self.doc().editor.line_of(pos);
        self.mouse.select_mode = SelectMode::Column;
        self.mouse.column_anchor = (line, self.column_at_x(x));
        self.select_only(Selection::caret(pos));
    }

    /// Ctrl+click: removes the caret at `pos` when there are several, otherwise adds `unit` as
    /// the new primary selection. Returns true when a caret was removed (nothing to drag).
    fn toggle_extra_caret(&mut self, pos: usize, unit: (usize, usize), count: u32) -> bool {
        let mut sels = self.doc().editor.selections().to_vec();
        if count == 1
            && sels.len() > 1
            && let Some(k) = sels.iter().position(|s| s.is_empty() && s.head == pos)
        {
            sels.remove(k);
            self.doc_mut().editor.set_selections(sels);
            self.after_move();
            return true;
        }
        sels.push(Selection::new(unit.0, unit.1));
        let primary = sels.len() - 1;
        self.doc_mut().editor.set_selections_with_primary(sels, primary);
        self.mouse.drag_sel = self.doc().editor.primary_index();
        false
    }

    /// Replaces all selections with `sel`, the one a drag extends.
    fn select_only(&mut self, sel: Selection) {
        self.doc_mut().editor.set_selections(vec![sel]);
        self.mouse.drag_sel = 0;
    }

    /// Starts a selection drag: the mouse is captured until the button is released.
    fn start_selecting(&mut self) {
        self.mouse.selecting = true;
        self.capture();
        self.doc_mut().editor.seal_undo();
    }

    /// Moves the caret unless the click is inside a selection, then shows the context menu.
    fn right_click_text(&mut self, x: f32, y: f32) {
        let pos = self.pos_at_point(x, y);
        let inside = self.doc().editor.selections().iter().any(|s| s.start() <= pos && pos <= s.end() && !s.is_empty());
        if !inside {
            self.doc_mut().editor.set_caret(pos);
            self.after_move();
        }
        self.text_context_menu();
    }

    fn capture(&mut self) {
        unsafe {
            SetCapture(self.hwnd);
        }
    }

    fn click_field(&mut self, fb: FindButton, x: f32, count: u32) {
        let rect = self.find.hits.iter().find(|(_, b)| *b == fb).map(|(r, _)| *r);
        let Some(r) = rect else { return };
        let ui = self.look.fonts.ui.clone();
        let field = match fb {
            FindButton::FindField => &mut self.find.find,
            FindButton::ReplaceField => &mut self.find.repl,
            _ => match &mut self.find.goto {
                Some(t) => t,
                None => return,
            },
        };
        if count >= 2 {
            field.select_all();
            return;
        }
        let text = field.text();
        let Ok(l) = self.dw.layout_str(&text, &ui, 100_000.0, 100.0) else { return };
        let (u, _) = crate::ui::gfx::hit_point(&l, x - r.l - 7.0 + field.scroll_x, 2.0);
        field.ed.set_caret(char_index_at_utf16(&text, u));
        self.invalidate();
    }
}

/// A click close enough in time and place to the previous one to count as its repeat.
fn is_repeat_click(previous: Instant, dx: f32, dy: f32) -> bool {
    let double_click_ms = unsafe { GetDoubleClickTime() } as u128;
    previous.elapsed().as_millis() < double_click_ms && dx.abs() < 4.0 && dy.abs() < 4.0
}

fn select_mode_for(count: u32) -> SelectMode {
    match count {
        2 => SelectMode::Word,
        3 => SelectMode::Line,
        _ => SelectMode::Char,
    }
}

/// What a click selects: nothing (a caret), the word or the whole line.
fn selection_unit_at(editor: &Editor, pos: usize, count: u32) -> (usize, usize) {
    match count {
        2 => movement::word_at(&editor.rope, pos),
        3 => full_line_at(editor, pos),
        _ => (pos, pos),
    }
}

/// The line holding `pos`, with its line break.
fn full_line_at(editor: &Editor, pos: usize) -> (usize, usize) {
    let line = editor.line_of(pos);
    (editor.line_start(line), editor.line_full_end(line))
}

/// Extends a selection anchored at `anchor` to cover the line `start..end`.
fn extend_by_lines(anchor: usize, start: usize, end: usize) -> Selection {
    if end > anchor { Selection::new(anchor.min(start), end) } else { Selection::new(anchor, start) }
}

/// The char index of the first char at or past the UTF-16 offset `u`.
fn char_index_at_utf16(text: &str, u: u32) -> usize {
    let mut acc = 0u32;
    let mut ch = 0;
    for c in text.chars() {
        if acc >= u {
            break;
        }
        acc += c.len_utf16() as u32;
        ch += 1;
    }
    ch
}
