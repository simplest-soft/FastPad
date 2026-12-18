//! A single-line text input built on the editor core (find, replace, go to line fields).

use crate::editor::movement::Motion;
use crate::editor::{EditKind, Editor};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Default)]
pub struct TextInput {
    pub ed: Editor,
    pub scroll_x: f32,
}

pub enum InputEvent {
    None,
    Changed,
    Moved,
}

impl TextInput {
    pub fn text(&self) -> String {
        self.ed.text()
    }

    pub fn set_text(&mut self, s: &str) {
        let s: String = s.lines().next().unwrap_or("").to_string();
        let len = self.ed.len_chars();
        self.ed.edit(EditKind::Other, vec![(0..len, s)], crate::editor::After::CaretAtEnd);
        self.ed.select_all();
    }

    pub fn select_all(&mut self) {
        self.ed.select_all();
    }

    /// Handles a key; returns what happened (None = not handled).
    pub fn key(&mut self, hwnd: HWND, vk: u16, ctrl: bool, shift: bool) -> InputEvent {
        let v = self.ed.version;
        match VIRTUAL_KEY(vk) {
            VK_LEFT => self.ed.move_carets(if ctrl { Motion::WordLeft } else { Motion::Left }, shift),
            VK_RIGHT => self.ed.move_carets(if ctrl { Motion::WordRight } else { Motion::Right }, shift),
            VK_HOME => self.ed.move_carets(Motion::DocStart, shift),
            VK_END => self.ed.move_carets(Motion::DocEnd, shift),
            VK_BACK if ctrl => self.ed.delete_word(false),
            VK_BACK => self.ed.backspace(),
            VK_DELETE if ctrl => self.ed.delete_word(true),
            VK_DELETE => self.ed.delete_forward(),
            _ if ctrl => match vk as u8 {
                b'A' => self.ed.select_all(),
                b'C' => self.copy_to_clipboard(hwnd, false),
                b'X' => self.copy_to_clipboard(hwnd, true),
                b'V' => self.paste_first_line(hwnd),
                b'Z' => {
                    self.ed.undo();
                }
                b'Y' => {
                    self.ed.redo();
                }
                _ => return InputEvent::None,
            },
            _ => return InputEvent::None,
        }
        if self.ed.version != v { InputEvent::Changed } else { InputEvent::Moved }
    }

    /// Copies the selection; a cut removes the text only once it is on the clipboard.
    fn copy_to_clipboard(&mut self, hwnd: HWND, cut: bool) {
        let t = self.ed.selected_text("");
        if !t.is_empty() && crate::platform::clipboard_set(hwnd, &t) && cut {
            self.ed.replace_selections(EditKind::Other, |_, _| String::new());
        }
    }

    /// A field holds one line: only the clipboard's first line is pasted.
    fn paste_first_line(&mut self, hwnd: HWND) {
        if let Some(t) = crate::platform::clipboard_get(hwnd) {
            self.ed.insert(t.lines().next().unwrap_or(""));
        }
    }

    pub fn char(&mut self, c: char) -> InputEvent {
        if c < ' ' || c == '\u{7F}' {
            return InputEvent::None;
        }
        self.ed.insert(&c.to_string());
        InputEvent::Changed
    }
}
