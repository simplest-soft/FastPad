//! The bar's controls: buttons, keys, tab order, focus and typing.

use super::{BACKGROUND_SEARCH_BYTES, FindButton};
use crate::app::textinput::InputEvent;
use crate::app::{App, Focus};
use crate::editor::Selection;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// The search option toggled by Alt+`vk` in the find bar.
fn option_for_alt_key(vk: u16) -> Option<FindButton> {
    match vk as u8 {
        b'C' => Some(FindButton::Case),
        b'W' => Some(FindButton::Word),
        b'R' => Some(FindButton::Regex),
        b'A' => Some(FindButton::AllTabs),
        _ => None,
    }
}

impl App {
    /// Activates a find-bar button.
    pub fn find_button(&mut self, b: FindButton) {
        match b {
            FindButton::Case => self.find.case = !self.find.case,
            FindButton::Word => self.find.word = !self.find.word,
            FindButton::Regex => self.find.regex = !self.find.regex,
            FindButton::AllTabs => self.find.all_tabs = !self.find.all_tabs,
            FindButton::Prev => self.find_next(false),
            FindButton::Next => self.find_next(true),
            FindButton::Close => self.close_find(),
            FindButton::ReplaceOne => self.replace_one(),
            FindButton::ReplaceAll => self.replace_all(),
            FindButton::ToggleReplace => self.find.replace = !self.find.replace,
            FindButton::FindField => self.focus = Focus::Find,
            FindButton::ReplaceField => self.focus = Focus::Replace,
            FindButton::GotoField => self.focus = Focus::Goto,
        }
        self.find.matches_valid = false;
        self.invalidate();
    }

    /// Keys while a bar field has focus. Returns true when handled.
    pub fn bar_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        let key = VIRTUAL_KEY(vk);
        if key == VK_ESCAPE {
            self.close_find();
            return true;
        }
        if key == VK_TAB && !ctrl && !alt {
            self.bar_tab(shift);
            return true;
        }
        match self.focus {
            Focus::FindButton(b) if !alt => self.bar_button_key(b, key, ctrl),
            Focus::Goto => self.goto_field_key(vk, ctrl, shift),
            _ if alt => self.bar_alt_key(vk),
            _ if key == VK_RETURN => {
                self.bar_submit(ctrl, shift);
                true
            }
            _ => self.search_field_key(vk, ctrl, shift),
        }
    }

    /// Enter or Space presses the focused bar button.
    fn bar_button_key(&mut self, b: FindButton, key: VIRTUAL_KEY, ctrl: bool) -> bool {
        if !matches!(key, VK_RETURN | VK_SPACE) || ctrl {
            return false;
        }
        self.find_button(b);
        self.invalidate();
        true
    }

    /// Enter goes to the line; other keys edit the field.
    fn goto_field_key(&mut self, vk: u16, ctrl: bool, shift: bool) -> bool {
        if VIRTUAL_KEY(vk) == VK_RETURN {
            self.goto_submit();
            return true;
        }
        let hwnd = self.hwnd;
        let Some(field) = &mut self.find.goto else { return false };
        let event = field.key(hwnd, vk, ctrl, shift);
        self.invalidate();
        !matches!(event, InputEvent::None)
    }

    /// Alt+C, W, R and A toggle the search options.
    fn bar_alt_key(&mut self, vk: u16) -> bool {
        let Some(b) = option_for_alt_key(vk) else { return false };
        self.find_button(b);
        true
    }

    /// Enter: in the replace field replaces (Ctrl: all), in the find field finds (Shift: back).
    fn bar_submit(&mut self, ctrl: bool, shift: bool) {
        match (self.focus == Focus::Replace, ctrl) {
            (true, true) => self.replace_all(),
            (true, false) => self.replace_one(),
            (false, _) => self.find_next(!shift),
        }
    }

    /// Editing keys of the find or replace field; a changed search text searches again.
    fn search_field_key(&mut self, vk: u16, ctrl: bool, shift: bool) -> bool {
        let hwnd = self.hwnd;
        let field = if self.focus == Focus::Replace { &mut self.find.repl } else { &mut self.find.find };
        let event = field.key(hwnd, vk, ctrl, shift);
        if matches!(event, InputEvent::Changed) && self.focus == Focus::Find {
            self.find.matches_valid = false;
            self.incremental_find();
        }
        self.invalidate();
        !matches!(event, InputEvent::None)
    }

    /// Controls of the bar in Tab order: the fields, then the buttons.
    pub fn bar_tab_order(&self) -> Vec<FindButton> {
        use FindButton::*;
        if self.find.goto.is_some() {
            return vec![GotoField, Close];
        }
        if !self.find.open {
            return Vec::new();
        }
        let r = self.find.replace;
        [FindField, ReplaceField, Case, Word, Regex, AllTabs, Prev, Next, ReplaceOne, ReplaceAll, ToggleReplace, Close]
            .into_iter()
            .filter(|b| r || !matches!(b, ReplaceField | ReplaceOne | ReplaceAll))
            .collect()
    }

    /// Tab and Shift+Tab: the next or previous control of the bar.
    pub fn bar_tab(&mut self, back: bool) {
        let order = self.bar_tab_order();
        if order.is_empty() {
            return;
        }
        let here = match self.focus {
            Focus::Find => Some(FindButton::FindField),
            Focus::Replace => Some(FindButton::ReplaceField),
            Focus::Goto => Some(FindButton::GotoField),
            Focus::FindButton(b) => Some(b),
            _ => None,
        };
        let n = order.len();
        let i = here.and_then(|h| order.iter().position(|&b| b == h)).unwrap_or(0);
        let next = order[if back { (i + n - 1) % n } else { (i + 1) % n }];
        self.focus_bar_control(next);
    }

    /// Gives a bar control keyboard focus (without pressing it).
    pub fn focus_bar_control(&mut self, b: FindButton) {
        self.focus = match b {
            FindButton::FindField => Focus::Find,
            FindButton::ReplaceField => Focus::Replace,
            FindButton::GotoField => Focus::Goto,
            b => Focus::FindButton(b),
        };
        self.invalidate();
    }

    pub fn bar_char(&mut self, c: char) {
        let r = match self.focus {
            Focus::FindButton(_) => return,
            Focus::Goto => match &mut self.find.goto {
                Some(t) => t.char(c),
                None => return,
            },
            Focus::Replace => self.find.repl.char(c),
            _ => self.find.find.char(c),
        };
        if matches!(r, crate::app::textinput::InputEvent::Changed) && self.focus == Focus::Find {
            self.find.matches_valid = false;
            self.incremental_find();
        }
        self.invalidate();
    }

    /// While typing in the find field, selects the first match from the selection start.
    pub fn incremental_find(&mut self) {
        if self.find.all_tabs {
            return;
        }
        let Some(s) = self.searcher() else { return };
        let e = &self.doc().editor;
        if e.rope.len_bytes() > BACKGROUND_SEARCH_BYTES {
            return;
        }
        let text = e.text();
        let from = e.rope.char_to_byte(e.primary().start());
        if let Some(r) = s.find_next(&text, from, true) {
            let (a, b) = (e.rope.byte_to_char(r.start), e.rope.byte_to_char(r.end));
            self.doc_mut().editor.set_selections(vec![Selection::new(a, b)]);
            self.center_on_caret_if_hidden();
        }
    }
}
