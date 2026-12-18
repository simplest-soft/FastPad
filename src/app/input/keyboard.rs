//! Key presses.

use crate::app::{App, Focus};
use crate::editor::Selection;
use crate::editor::movement::Motion;
use crate::shortcuts::{Command, KeyChord};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

impl App {
    /// WM_KEYDOWN / WM_SYSKEYDOWN. Returns true when handled.
    pub fn on_key_down(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        if matches!(VIRTUAL_KEY(vk), VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) {
            return false;
        }
        self.clear_hover_tip();
        self.reset_blink();
        if self.keys.is_some() {
            return self.keys_key(vk, ctrl, shift, alt);
        }
        // F6 / Shift+F6 move between the editor and the find bar.
        if VIRTUAL_KEY(vk) == VK_F6 && !ctrl && !alt {
            return self.cycle_region(shift);
        }
        // Context menu from the keyboard.
        if (VIRTUAL_KEY(vk) == VK_F10 && shift && !ctrl && !alt) || VIRTUAL_KEY(vk) == VK_APPS {
            self.keyboard_context_menu();
            return true;
        }
        if let Some(r) = self.chrome_key(vk, ctrl, shift, alt) {
            return r;
        }
        if self.focus == Focus::Preview {
            if self.preview_key(vk, ctrl, shift, alt) {
                return true;
            }
            // Commands still work; editing keys do not reach the hidden caret.
            if let Some(c) = self.keymap.lookup(KeyChord::new(ctrl, shift, alt, vk)) {
                self.exec(c);
                return true;
            }
            return false;
        }
        if self.bar_focused() {
            // Commands that make sense from the bar.
            let chord = KeyChord::new(ctrl, shift, alt, vk);
            if let Some(c) = self.keymap.lookup(chord)
                && matches!(
                    c,
                    Command::Find
                        | Command::Replace
                        | Command::FindInTabs
                        | Command::FindNext
                        | Command::FindPrev
                        | Command::GoToLine
                        | Command::NextTab
                        | Command::PrevTab
                        | Command::Save
                        | Command::NewTab
                        | Command::CloseTab
                )
            {
                self.exec(c);
                return true;
            }
            if self.bar_key(vk, ctrl, shift, alt) {
                return true;
            }
        }
        let chord = KeyChord::new(ctrl, shift, alt, vk);
        if let Some(c) = self.keymap.lookup(chord) {
            self.exec(c);
            return true;
        }
        // Editing keys never reach the hidden editor caret from a bar button.
        if alt || matches!(self.focus, Focus::FindButton(_)) {
            return false;
        }
        if self.compare.is_some() {
            let page = self.compare_visible_rows() as f64 - 1.0;
            match VIRTUAL_KEY(vk) {
                VK_UP => self.compare_scroll_by(-1.0),
                VK_DOWN => self.compare_scroll_by(1.0),
                VK_PRIOR => self.compare_scroll_by(-page),
                VK_NEXT => self.compare_scroll_by(page),
                VK_HOME if ctrl => self.compare_scroll_by(-1e12),
                VK_END if ctrl => self.compare_scroll_by(1e12),
                VK_ESCAPE => {
                    self.compare = None;
                    self.invalidate();
                }
                _ => return false,
            }
            return true;
        }
        let k = VIRTUAL_KEY(vk);
        let eol = self.doc().line_ending.as_str();
        match k {
            VK_ESCAPE => {
                if self.find.bar_height() > 0.0 {
                    self.close_find();
                } else if self.doc().editor.selections().len() > 1 || self.doc().editor.has_selection() {
                    let p = self.doc().editor.primary();
                    self.doc_mut().editor.set_selections(vec![Selection::caret(p.head)]);
                    self.after_move();
                } else {
                    return false;
                }
            }
            VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                let motion = match (k, ctrl) {
                    (VK_LEFT, false) => Motion::Left,
                    (VK_LEFT, true) => Motion::WordLeft,
                    (VK_RIGHT, false) => Motion::Right,
                    (VK_RIGHT, true) => Motion::WordRight,
                    (VK_HOME, false) => Motion::Home,
                    (VK_HOME, true) => Motion::DocStart,
                    (VK_END, false) => Motion::End,
                    _ => Motion::DocEnd,
                };
                self.goal_cols = None;
                self.doc_mut().editor.move_carets(motion, shift);
                self.doc_mut().editor.seal_undo();
                self.after_move();
            }
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                if ctrl && (k == VK_UP || k == VK_DOWN) {
                    self.scroll_by_lines(if k == VK_UP { -1.0 } else { 1.0 });
                    return true;
                }
                let page = self.visible_lines().saturating_sub(1).max(1) as isize;
                let delta = match k {
                    VK_UP => -1,
                    VK_DOWN => 1,
                    VK_PRIOR => -page,
                    _ => page,
                };
                let goals = match &self.goal_cols {
                    Some(g) if g.len() == self.doc().editor.selections().len() => g.clone(),
                    _ => self.doc().editor.goal_columns(),
                };
                self.doc_mut().editor.move_vertical(delta, shift, &goals);
                self.doc_mut().editor.seal_undo();
                if matches!(k, VK_PRIOR | VK_NEXT) {
                    let s = self.doc().view.scroll_line;
                    self.set_scroll(s + delta as f64);
                }
                self.after_move();
                self.goal_cols = Some(goals);
            }
            VK_BACK => {
                self.edit_op(|e| if ctrl { e.delete_word(false) } else { e.backspace() });
            }
            VK_DELETE => {
                if shift && !ctrl {
                    self.copy(true);
                } else {
                    self.edit_op(|e| if ctrl { e.delete_word(true) } else { e.delete_forward() });
                }
            }
            VK_RETURN => {
                if ctrl {
                    return false;
                }
                self.edit_op(|e| e.newline(eol));
            }
            VK_TAB => {
                if ctrl {
                    return false;
                }
                let multi_line = self.doc().editor.selections().iter().any(|s| !s.is_empty() && self.doc().editor.line_of(s.start()) != self.doc().editor.line_of(s.end()));
                if shift {
                    self.edit_op(|e| e.unindent_lines());
                } else if multi_line {
                    self.edit_op(|e| e.indent_lines());
                } else {
                    self.edit_op(|e| e.tab());
                }
            }
            VK_INSERT if shift && !ctrl => self.paste(),
            VK_INSERT if ctrl && !shift => self.copy(false),
            _ => return false,
        }
        true
    }
}
