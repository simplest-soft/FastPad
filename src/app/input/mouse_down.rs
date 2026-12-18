//! Mouse button presses on every area, and clicks in the find bar fields.

use super::{Area, Button, SelectMode};
use crate::app::find::FindButton;
use crate::app::paint::TEXT_PAD;
use crate::app::{App, Focus};
use crate::editor::Selection;
use crate::editor::movement;
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

impl App {
    pub fn on_mouse_down(&mut self, b: Button, x: f32, y: f32, ctrl: bool, shift: bool, alt: bool) {
        self.clear_hover_tip();
        // Click count (double / triple click).
        let count = match self.mouse.last_click {
            Some((t, lx, ly, n)) if b == Button::Left && t.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128 && (lx - x).abs() < 4.0 && (ly - y).abs() < 4.0 => {
                n % 3 + 1
            }
            _ => 1,
        };
        if b == Button::Left {
            self.mouse.last_click = Some((Instant::now(), x, y, count));
        }
        let area = self.area_at(x, y);
        // The shortcuts editor: clicks inside go to it, clicks elsewhere close it.
        if self.keys.is_some() {
            if let Area::Keys(h) = area {
                self.keys_mouse_down(h, b == Button::Left && count == 2);
                return;
            }
            self.close_shortcuts();
        }
        // Clicking outside a bar field returns focus to the editor (clicks in the focused
        // preview keep it there).
        let in_preview = self.focus == Focus::Preview && matches!(area, Area::Preview | Area::PreviewLink(_));
        if !matches!(area, Area::Find(_) | Area::FindBar) && self.focus != Focus::Editor && !in_preview && b == Button::Left {
            if self.find.goto.is_some() {
                self.find.goto = None;
            }
            self.focus = Focus::Editor;
            self.invalidate();
        }
        match (b, area) {
            (Button::Left, Area::Tab(i)) => {
                self.activate(i);
                self.mouse.drag_tab = Some((i, x, false));
                self.capture();
            }
            (Button::Middle, Area::Tab(i) | Area::TabClose(i)) => {
                self.close_tab(i);
            }
            (Button::Left, Area::TabClose(i)) => {
                self.close_tab(i);
            }
            (Button::Left, Area::NewTab) => {
                self.new_tab();
            }
            (Button::Left, Area::PreviewButton) => {
                self.toggle_preview();
            }
            (Button::Left, Area::TabStrip) if count == 2 => {
                self.new_tab();
            }
            (Button::Right, Area::Tab(i)) => self.tab_context_menu(i),
            (Button::Left, Area::Find(fb)) => {
                self.find_button(fb);
                if matches!(fb, FindButton::FindField | FindButton::ReplaceField | FindButton::GotoField) {
                    self.click_field(fb, x, count);
                }
            }
            (Button::Left, Area::Status(k)) => self.status_click(k),
            (Button::Left, Area::CompareButton(cb)) => self.compare_button(cb),
            (Button::Left, Area::CompareScroll) => {
                self.mouse.dragging_compare_scroll = true;
                self.capture();
                self.compare_scroll_to_y(y);
            }
            (Button::Left, Area::Divider) => {
                self.mouse.dragging_divider = true;
                self.capture();
                self.invalidate();
            }
            (Button::Left, Area::PreviewLink(i)) => self.open_preview_link(i),
            (Button::Left, Area::VScroll) => {
                let track = self.geom.vscroll;
                let total = self.max_scroll();
                let visible = self.visible_lines() as f64;
                let thumb = Self::vthumb(track, self.doc().view.scroll_line, total, visible);
                if thumb.contains(x, y) {
                    self.mouse.dragging_vscroll = Some(y - thumb.t);
                    self.capture();
                } else {
                    let page = (self.visible_lines() as f64 - 1.0).max(1.0);
                    let s = self.doc().view.scroll_line;
                    self.set_scroll(if y < thumb.t { s - page } else { s + page });
                }
            }
            (Button::Left, Area::HScroll) => {
                let track = self.geom.hscroll.unwrap();
                let content = self.view.max_width + TEXT_PAD * 2.0 + self.look.fonts.m.char_w * 4.0;
                let thumb = Self::hthumb(track, self.doc().view.scroll_x, content, self.geom.text.w());
                if thumb.contains(x, y) {
                    self.mouse.dragging_hscroll = Some(x - thumb.l);
                    self.capture();
                } else {
                    let sx = self.doc().view.scroll_x;
                    let page = self.geom.text.w() * 0.8;
                    self.set_scroll_x(if x < thumb.l { sx - page } else { sx + page });
                }
            }
            (Button::Left, Area::Gutter) => {
                let p = self.pos_at_point(self.geom.text.l + 1.0, y);
                let e = &self.doc().editor;
                let line = e.line_of(p);
                let (a, b) = (e.line_start(line), e.line_full_end(line));
                if shift {
                    let anchor = e.primary().anchor;
                    let sel = if b > anchor { Selection::new(anchor.min(a), b) } else { Selection::new(anchor, a) };
                    self.doc_mut().editor.set_selections(vec![sel]);
                } else {
                    self.doc_mut().editor.set_selections(vec![Selection::new(a, b)]);
                }
                self.mouse.selecting = true;
                self.mouse.select_mode = SelectMode::Line;
                self.mouse.select_origin = (a, b);
                self.mouse.drag_sel = 0;
                self.capture();
                self.doc_mut().editor.seal_undo();
                self.after_move();
            }
            (Button::Left, Area::Text) => {
                let p = self.pos_at_point(x, y);
                let e = &self.ws.docs.as_slice()[self.ws.docs.active()].editor;
                let (a, b) = match count {
                    2 => movement::word_at(&e.rope, p),
                    3 => {
                        let l = e.line_of(p);
                        (e.line_start(l), e.line_full_end(l))
                    }
                    _ => (p, p),
                };
                self.mouse.select_mode = match count {
                    2 => SelectMode::Word,
                    3 => SelectMode::Line,
                    _ => SelectMode::Char,
                };
                self.mouse.select_origin = (a, b);
                let mut sels = e.selections().to_vec();
                if alt && count == 1 && !self.wrap_on() {
                    // Column selection.
                    let line = e.line_of(p);
                    self.mouse.select_mode = SelectMode::Column;
                    self.mouse.column_anchor = (line, self.column_at_x(x));
                    self.doc_mut().editor.set_selections(vec![Selection::caret(p)]);
                    self.mouse.drag_sel = 0;
                } else if ctrl {
                    // Add a caret (or remove one already there).
                    if count == 1
                        && sels.len() > 1
                        && let Some(k) = sels.iter().position(|s| s.is_empty() && s.head == p)
                    {
                        sels.remove(k);
                        self.doc_mut().editor.set_selections(sels);
                        self.after_move();
                        return;
                    }
                    sels.push(Selection::new(a, b));
                    let n = sels.len() - 1;
                    self.doc_mut().editor.set_selections_with_primary(sels, n);
                    self.mouse.drag_sel = self.doc().editor.primary_index();
                } else if shift && count == 1 {
                    let anchor = e.primary().anchor;
                    self.doc_mut().editor.set_selections(vec![Selection::new(anchor, p)]);
                    self.mouse.drag_sel = 0;
                } else {
                    self.doc_mut().editor.set_selections(vec![Selection::new(a, b)]);
                    self.mouse.drag_sel = 0;
                }
                self.mouse.selecting = true;
                self.capture();
                self.doc_mut().editor.seal_undo();
                self.goal_cols = None;
                self.after_move();
            }
            (Button::Right, Area::Text) => {
                // Move the caret unless clicking inside a selection.
                let p = self.pos_at_point(x, y);
                let inside = self.doc().editor.selections().iter().any(|s| s.start() <= p && p <= s.end() && !s.is_empty());
                if !inside {
                    self.doc_mut().editor.set_caret(p);
                    self.after_move();
                }
                self.text_context_menu();
            }
            _ => {}
        }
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
        let mut acc = 0u32;
        let mut ch = 0;
        for c in text.chars() {
            if acc >= u {
                break;
            }
            acc += c.len_utf16() as u32;
            ch += 1;
        }
        field.ed.set_caret(ch);
        self.invalidate();
    }
}
