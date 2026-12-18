//! Key presses.

use crate::app::{App, Focus};
use crate::editor::Selection;
use crate::editor::movement::Motion;
use crate::shortcuts::{Command, KeyChord};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

impl App {
    /// WM_KEYDOWN / WM_SYSKEYDOWN. Returns true when handled.
    pub fn on_key_down(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        if is_modifier_key(vk) {
            return false;
        }
        self.clear_hover_tip();
        self.reset_blink();
        if self.keys.is_some() {
            return self.keys_key(vk, ctrl, shift, alt);
        }
        let key = VIRTUAL_KEY(vk);
        let chord = KeyChord::new(ctrl, shift, alt, vk);
        // F6 / Shift+F6 move between the editor and the find bar.
        if key == VK_F6 && !ctrl && !alt {
            return self.cycle_region(shift);
        }
        if is_context_menu_key(key, ctrl, shift, alt) {
            self.keyboard_context_menu();
            return true;
        }
        if let Some(handled) = self.chrome_key(vk, ctrl, shift, alt) {
            return handled;
        }
        if self.focus == Focus::Preview {
            return self.preview_key(vk, ctrl, shift, alt) || self.run_bound_command(chord);
        }
        if self.bar_focused() && self.find_bar_key(chord) {
            return true;
        }
        if self.run_bound_command(chord) {
            return true;
        }
        // Editing keys never reach the hidden editor caret from a bar button.
        if alt || matches!(self.focus, Focus::FindButton(_)) {
            return false;
        }
        if self.compare.is_some() {
            return self.compare_key(key, ctrl);
        }
        self.editor_key(key, ctrl, shift)
    }

    /// Runs the command bound to `chord`, if any.
    fn run_bound_command(&mut self, chord: KeyChord) -> bool {
        let Some(command) = self.keymap.lookup(chord) else { return false };
        self.exec(command);
        true
    }

    /// A key in the find bar: the commands that make sense there, then the bar's own keys.
    fn find_bar_key(&mut self, chord: KeyChord) -> bool {
        if let Some(command) = self.keymap.lookup(chord)
            && is_find_bar_command(command)
        {
            self.exec(command);
            return true;
        }
        self.bar_key(chord.vk, chord.ctrl, chord.shift, chord.alt)
    }

    /// Scrolling keys of the compare view; Escape closes it.
    fn compare_key(&mut self, key: VIRTUAL_KEY, ctrl: bool) -> bool {
        let page = self.compare_visible_rows() as f64 - 1.0;
        match key {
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
        true
    }

    /// Caret movement and editing keys in the editor.
    fn editor_key(&mut self, key: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        match key {
            VK_ESCAPE => return self.escape_in_editor(),
            VK_LEFT | VK_RIGHT | VK_HOME | VK_END => self.move_horizontally(key, ctrl, shift),
            VK_UP | VK_DOWN if ctrl => self.scroll_by_lines(if key == VK_UP { -1.0 } else { 1.0 }),
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => self.move_vertically(key, shift),
            VK_BACK => self.edit_op(|e| if ctrl { e.delete_word(false) } else { e.backspace() }),
            VK_DELETE if shift && !ctrl => self.copy(true),
            VK_DELETE => self.edit_op(|e| if ctrl { e.delete_word(true) } else { e.delete_forward() }),
            VK_RETURN if !ctrl => {
                let eol = self.doc().line_ending.as_str();
                self.edit_op(|e| e.newline(eol));
            }
            VK_TAB if !ctrl => self.tab_key(shift),
            VK_INSERT if shift && !ctrl => self.paste(),
            VK_INSERT if ctrl && !shift => self.copy(false),
            _ => return false,
        }
        true
    }

    /// Escape closes the find bar, else collapses the selections to the primary caret.
    fn escape_in_editor(&mut self) -> bool {
        if self.find.bar_height() > 0.0 {
            self.close_find();
            return true;
        }
        let editor = &self.doc().editor;
        if editor.selections().len() <= 1 && !editor.has_selection() {
            return false;
        }
        let head = editor.primary().head;
        self.doc_mut().editor.set_selections(vec![Selection::caret(head)]);
        self.after_move();
        true
    }

    fn move_horizontally(&mut self, key: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        self.goal_cols = None;
        self.doc_mut().editor.move_carets(horizontal_motion(key, ctrl), shift);
        self.doc_mut().editor.seal_undo();
        self.after_move();
    }

    /// Up, Down, Page Up and Page Down, keeping each caret's goal column.
    fn move_vertically(&mut self, key: VIRTUAL_KEY, shift: bool) {
        let page = self.visible_lines().saturating_sub(1).max(1) as isize;
        let delta = match key {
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
        if matches!(key, VK_PRIOR | VK_NEXT) {
            let scroll = self.doc().view.scroll_line;
            self.set_scroll(scroll + delta as f64);
        }
        self.after_move();
        self.goal_cols = Some(goals);
    }

    /// Tab indents a multi-line selection or inserts a tab; Shift+Tab unindents.
    fn tab_key(&mut self, shift: bool) {
        let editor = &self.doc().editor;
        let spans_lines = editor.selections().iter().any(|s| !s.is_empty() && editor.line_of(s.start()) != editor.line_of(s.end()));
        if shift {
            self.edit_op(|e| e.unindent_lines());
        } else if spans_lines {
            self.edit_op(|e| e.indent_lines());
        } else {
            self.edit_op(|e| e.tab());
        }
    }
}

fn is_modifier_key(vk: u16) -> bool {
    matches!(VIRTUAL_KEY(vk), VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN)
}

/// Shift+F10 or the Menu key.
fn is_context_menu_key(key: VIRTUAL_KEY, ctrl: bool, shift: bool, alt: bool) -> bool {
    (key == VK_F10 && shift && !ctrl && !alt) || key == VK_APPS
}

/// Commands that still run while the find bar has the keyboard focus.
fn is_find_bar_command(command: Command) -> bool {
    matches!(
        command,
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
}

fn horizontal_motion(key: VIRTUAL_KEY, ctrl: bool) -> Motion {
    match (key, ctrl) {
        (VK_LEFT, false) => Motion::Left,
        (VK_LEFT, true) => Motion::WordLeft,
        (VK_RIGHT, false) => Motion::Right,
        (VK_RIGHT, true) => Motion::WordRight,
        (VK_HOME, false) => Motion::Home,
        (VK_HOME, true) => Motion::DocStart,
        (VK_END, false) => Motion::End,
        _ => Motion::DocEnd,
    }
}
