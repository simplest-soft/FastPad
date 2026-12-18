//! Requests from assistive technology, carried out on the UI thread.

use super::{
    COMPARE_BUTTON, COMPARE_LEFT, COMPARE_RIGHT, DIFF, EDITOR, FIND_BUTTONS, ID_MASK, KEYS_CHANGE, KEYS_CLOSE, KEYS_FILTER, KEYS_REMOVE, KEYS_RESET, LINK, NEW_TAB, PREVIEW,
    PREVIEW_TOGGLE, SHORTCUT, STATUS_ITEM, STATUS_KINDS, TAB, TAB_CLOSE, find_control, status_help,
};
use crate::a11y::{self, Action};
use crate::app::keys::KeysHit;
use crate::app::{App, Focus};
use crate::editor::Selection;
use crate::shortcuts::Command;

impl App {
    /// Carries out requests from assistive technology (on the UI thread).
    pub fn run_a11y_actions(&mut self) {
        let actions = std::mem::take(&mut a11y::lock(&self.uia.shared).actions);
        for a in actions {
            self.a11y_action(a);
        }
        self.invalidate();
    }

    pub fn a11y_action(&mut self, a: Action) {
        match a {
            Action::Invoke(id) if id & !ID_MASK == TAB => {
                if let Some(i) = self.ws.docs.iter().position(|d| d.id as u32 & ID_MASK == id & ID_MASK) {
                    self.activate(i);
                }
            }
            // Focusing a tab selects it too (tabs follow focus), and puts the focus on the strip.
            Action::Focus(id) if id & !ID_MASK == TAB => {
                if let Some(i) = self.ws.docs.iter().position(|d| d.id as u32 & ID_MASK == id & ID_MASK) {
                    self.activate(i);
                    self.focus = Focus::TabStrip(i);
                }
            }
            Action::Focus(NEW_TAB) => self.focus = Focus::TabStrip(self.ws.docs.len()),
            Action::Focus(PREVIEW_TOGGLE) if self.geom.preview_button.is_some() => self.focus = Focus::TabStrip(self.ws.docs.len() + 1),
            Action::Focus(id) if (STATUS_ITEM..STATUS_ITEM + STATUS_KINDS.len() as u32).contains(&id) => {
                let k = STATUS_KINDS[(id - STATUS_ITEM) as usize];
                if self.status_targets().contains(&k) {
                    self.focus = Focus::Status(k);
                }
            }
            Action::Focus(COMPARE_RIGHT) if self.compare.is_some() => self.focus = Focus::CompareRight,
            Action::Focus(id @ COMPARE_BUTTON..=85) if self.compare.is_some() => {
                self.focus = Focus::CompareButton(crate::app::chrome::COMPARE_ORDER[(id - COMPARE_BUTTON) as usize]);
            }
            Action::Invoke(id) if id & !ID_MASK == TAB_CLOSE => {
                if let Some(i) = self.ws.docs.iter().position(|d| d.id as u32 & ID_MASK == id & ID_MASK) {
                    self.close_tab(i);
                }
            }
            Action::Invoke(id) if id & !ID_MASK == SHORTCUT => {
                if let Some(p) = &self.keys
                    && let Some(i) = p.visible(&self.keymap).iter().position(|c| Command::ALL.iter().position(|x| x == c) == Some((id & ID_MASK) as usize))
                {
                    self.keys_mouse_down(KeysHit::Row(i), false);
                }
            }
            Action::Invoke(id) if id & !ID_MASK == DIFF => self.compare_goto((id & ID_MASK) as usize),
            Action::Invoke(id) if id & !ID_MASK == LINK => self.open_preview_link((id & ID_MASK) as usize),
            Action::Focus(id) if id & !ID_MASK == LINK => self.preview_focus_link((id & ID_MASK) as usize),
            Action::Focus(PREVIEW) if self.geom.preview.is_some() => {
                self.focus = Focus::Preview;
                self.preview.focus_link = None;
                self.invalidate();
            }
            Action::Invoke(id @ COMPARE_BUTTON..=85) => {
                let b = crate::app::chrome::COMPARE_ORDER[(id - COMPARE_BUTTON) as usize];
                if self.compare.is_some() {
                    self.compare_button(b);
                }
            }
            Action::ScrollTo(PREVIEW, pos) => self.preview_scroll_to(pos),
            Action::ScrollTo(id @ (COMPARE_LEFT | COMPARE_RIGHT), pos) => {
                let visible = self.compare_visible_rows() as f64;
                if let Some(c) = &mut self.compare {
                    let rope = if id == COMPARE_LEFT { &c.left_rope } else { &c.right_rope };
                    let line = rope.char_to_line(pos.min(rope.len_chars()));
                    let row = c.rows.iter().position(|r| if id == COMPARE_LEFT { r.l } else { r.r } == Some(line));
                    if let Some(row) = row
                        && !c.shown.iter().any(|&(r, _)| r == row)
                    {
                        c.scroll = (row as f64 - visible / 3.0).max(0.0);
                    }
                }
            }
            Action::Invoke(NEW_TAB) => self.exec(Command::NewTab),
            Action::Invoke(PREVIEW_TOGGLE) => self.toggle_preview(),
            Action::Invoke(KEYS_CLOSE) => self.close_shortcuts(),
            Action::Invoke(id @ (KEYS_CHANGE | KEYS_REMOVE | KEYS_RESET)) => {
                if let Some(i) = self.keys.as_ref().map(|p| p.selected) {
                    let hit = match id {
                        KEYS_CHANGE => KeysHit::Change(i),
                        KEYS_REMOVE => KeysHit::Remove(i),
                        _ => KeysHit::Reset(i),
                    };
                    self.keys_mouse_down(hit, false);
                }
            }
            Action::Invoke(id) if (STATUS_ITEM..STATUS_ITEM + STATUS_KINDS.len() as u32).contains(&id) => {
                let k = STATUS_KINDS[(id - STATUS_ITEM) as usize];
                if !status_help(k).is_empty() {
                    self.status_click(k);
                }
            }
            // Clients may focus a control before using it: focusing a field moves the keyboard
            // focus there, focusing a button does nothing (it is not a press).
            Action::Invoke(id) if (11..=23).contains(&id) => {
                if let Some(b) = FIND_BUTTONS.iter().copied().find(|b| find_control(*b, self.find.replace).0 == id) {
                    self.find_button(b);
                }
            }
            Action::Focus(id @ 11..=23) => {
                // Focus only: a button is not pressed.
                if let Some(b) = FIND_BUTTONS.iter().copied().find(|b| find_control(*b, self.find.replace).0 == id)
                    && self.bar_tab_order().contains(&b)
                {
                    self.focus_bar_control(b);
                }
            }
            Action::Focus(EDITOR | COMPARE_LEFT) => {
                self.focus = Focus::Editor;
            }
            Action::SetValue(id, v) => match id {
                11 => {
                    self.find.find.set_text(&v);
                    self.find.matches_valid = false;
                    self.incremental_find();
                }
                12 => self.find.repl.set_text(&v),
                13 => {
                    if let Some(t) = &mut self.find.goto {
                        t.set_text(&v);
                    }
                }
                KEYS_FILTER => {
                    if let Some(p) = &mut self.keys {
                        p.filter.set_text(&v);
                        p.selected = 0;
                        p.scroll = 0;
                    }
                }
                _ => {}
            },
            // The editor is only shown (and only in the tree) outside the shortcuts editor and
            // the compare view.
            Action::Select(EDITOR, a, b) if self.keys.is_none() && self.compare.is_none() => {
                let len = self.doc().editor.len_chars();
                self.doc_mut().editor.set_selections(vec![Selection { anchor: a.min(len), head: b.min(len) }]);
                self.focus = Focus::Editor;
                self.ensure_caret_visible();
            }
            Action::ScrollTo(EDITOR, pos) if self.keys.is_none() && self.compare.is_none() => {
                let line = self.doc().editor.rope.char_to_line(pos.min(self.doc().editor.len_chars()));
                if !self.view.placed.iter().any(|p| p.line == line) {
                    self.doc_mut().view.scroll_line = line.saturating_sub(3) as f64;
                }
            }
            _ => {}
        }
    }
}
