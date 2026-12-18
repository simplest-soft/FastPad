//! Requests from assistive technology, carried out on the UI thread.

use super::{
    COMPARE_BUTTON, COMPARE_LEFT, COMPARE_RIGHT, DIFF, EDITOR, FIND_BUTTONS, ID_MASK, KEYS_CHANGE, KEYS_CLOSE, KEYS_FILTER, KEYS_REMOVE, KEYS_RESET, LINK, NEW_TAB, PREVIEW,
    PREVIEW_TOGGLE, SHORTCUT, STATUS_ITEM, STATUS_KINDS, TAB, TAB_CLOSE, find_control, status_help,
};
use crate::a11y::{self, Action};
use crate::app::compare::CompareButton;
use crate::app::find::FindButton;
use crate::app::keys::KeysHit;
use crate::app::logic::StatusKind;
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
            Action::Invoke(id) => self.a11y_invoke(id),
            Action::Focus(id) => self.a11y_focus_node(id),
            Action::ScrollTo(id, pos) => self.a11y_scroll_to(id, pos),
            Action::SetValue(id, v) => self.a11y_set_value(id, &v),
            Action::Select(id, a, b) => self.a11y_select(id, a, b),
        }
    }

    /// Clicks a button, flips a toggle, or selects a tab or list item.
    fn a11y_invoke(&mut self, id: u32) {
        match id {
            _ if kind_of(id) == TAB => {
                if let Some(i) = self.tab_of(id) {
                    self.activate(i);
                }
            }
            _ if kind_of(id) == TAB_CLOSE => {
                if let Some(i) = self.tab_of(id) {
                    self.close_tab(i);
                }
            }
            _ if kind_of(id) == SHORTCUT => self.invoke_shortcut_row(index_of(id)),
            _ if kind_of(id) == DIFF => self.compare_goto(index_of(id)),
            _ if kind_of(id) == LINK => self.open_preview_link(index_of(id)),
            COMPARE_BUTTON..=85 => {
                if self.compare.is_some() {
                    self.compare_button(compare_button_of(id));
                }
            }
            NEW_TAB => self.exec(Command::NewTab),
            PREVIEW_TOGGLE => self.toggle_preview(),
            KEYS_CLOSE => self.close_shortcuts(),
            KEYS_CHANGE | KEYS_REMOVE | KEYS_RESET => self.invoke_shortcut_button(id),
            _ if status_kind_of(id).is_some() => {
                let k = status_kind_of(id).unwrap();
                if !status_help(k).is_empty() {
                    self.status_click(k);
                }
            }
            11..=23 => {
                if let Some(b) = self.find_button_of(id) {
                    self.find_button(b);
                }
            }
            _ => {}
        }
    }

    /// Gives keyboard focus to a node. Clients may focus a control before using it: focusing
    /// a field moves the keyboard focus there, focusing a button does nothing (it is not a
    /// press). Focusing a tab selects it too (tabs follow focus).
    fn a11y_focus_node(&mut self, id: u32) {
        match id {
            _ if kind_of(id) == TAB => {
                if let Some(i) = self.tab_of(id) {
                    self.activate(i);
                    self.focus = Focus::TabStrip(i);
                }
            }
            NEW_TAB => self.focus = Focus::TabStrip(self.ws.docs.len()),
            PREVIEW_TOGGLE if self.geom.preview_button.is_some() => self.focus = Focus::TabStrip(self.ws.docs.len() + 1),
            _ if status_kind_of(id).is_some() => {
                let k = status_kind_of(id).unwrap();
                if self.status_targets().contains(&k) {
                    self.focus = Focus::Status(k);
                }
            }
            COMPARE_RIGHT if self.compare.is_some() => self.focus = Focus::CompareRight,
            COMPARE_BUTTON..=85 if self.compare.is_some() => self.focus = Focus::CompareButton(compare_button_of(id)),
            _ if kind_of(id) == LINK => self.preview_focus_link(index_of(id)),
            PREVIEW if self.geom.preview.is_some() => {
                self.focus = Focus::Preview;
                self.preview.focus_link = None;
                self.invalidate();
            }
            11..=23 => {
                if let Some(b) = self.find_button_of(id)
                    && self.bar_tab_order().contains(&b)
                {
                    self.focus_bar_control(b);
                }
            }
            EDITOR | COMPARE_LEFT => self.focus = Focus::Editor,
            _ => {}
        }
    }

    fn a11y_scroll_to(&mut self, id: u32, pos: usize) {
        match id {
            PREVIEW => self.preview_scroll_to(pos),
            COMPARE_LEFT | COMPARE_RIGHT => self.scroll_compare_to(id == COMPARE_LEFT, pos),
            EDITOR if self.editor_shown() => {
                let line = self.doc().editor.rope.char_to_line(pos.min(self.doc().editor.len_chars()));
                if !self.view.placed.iter().any(|p| p.line == line) {
                    self.doc_mut().view.scroll_line = line.saturating_sub(3) as f64;
                }
            }
            _ => {}
        }
    }

    /// Replaces the text of a find bar field or of the shortcuts filter.
    fn a11y_set_value(&mut self, id: u32, v: &str) {
        match id {
            11 => {
                self.find.find.set_text(v);
                self.find.matches_valid = false;
                self.incremental_find();
            }
            12 => self.find.repl.set_text(v),
            13 => {
                if let Some(t) = &mut self.find.goto {
                    t.set_text(v);
                }
            }
            KEYS_FILTER => {
                if let Some(p) = &mut self.keys {
                    p.filter.set_text(v);
                    p.selected = 0;
                    p.scroll = 0;
                }
            }
            _ => {}
        }
    }

    fn a11y_select(&mut self, id: u32, a: usize, b: usize) {
        if id != EDITOR || !self.editor_shown() {
            return;
        }
        let len = self.doc().editor.len_chars();
        self.doc_mut().editor.set_selections(vec![Selection { anchor: a.min(len), head: b.min(len) }]);
        self.focus = Focus::Editor;
        self.ensure_caret_visible();
    }

    /// The editor is only shown (and only in the tree) outside the shortcuts editor and the
    /// compare view.
    fn editor_shown(&self) -> bool {
        self.keys.is_none() && self.compare.is_none()
    }

    /// Scrolls a side of the compare view to the row of `pos` unless it is on screen.
    fn scroll_compare_to(&mut self, left: bool, pos: usize) {
        let visible = self.compare_visible_rows() as f64;
        let Some(c) = &mut self.compare else { return };
        let rope = if left { &c.left_rope } else { &c.right_rope };
        let line = rope.char_to_line(pos.min(rope.len_chars()));
        let row = c.rows.iter().position(|r| if left { r.l } else { r.r } == Some(line));
        if let Some(row) = row
            && !c.shown.iter().any(|&(r, _)| r == row)
        {
            c.scroll = (row as f64 - visible / 3.0).max(0.0);
        }
    }

    /// Selects the row of the command with index `command` in `Command::ALL`, if it is listed.
    fn invoke_shortcut_row(&mut self, command: usize) {
        let row = self.keys.as_ref().and_then(|p| p.visible(&self.keymap).iter().position(|c| Command::ALL.iter().position(|x| x == c) == Some(command)));
        if let Some(i) = row {
            self.keys_mouse_down(KeysHit::Row(i), false);
        }
    }

    /// Change, Remove or Reset for the selected row of the shortcuts editor.
    fn invoke_shortcut_button(&mut self, id: u32) {
        let Some(i) = self.keys.as_ref().map(|p| p.selected) else { return };
        let hit = match id {
            KEYS_CHANGE => KeysHit::Change(i),
            KEYS_REMOVE => KeysHit::Remove(i),
            _ => KeysHit::Reset(i),
        };
        self.keys_mouse_down(hit, false);
    }

    /// The tab whose document id is in `id`.
    fn tab_of(&self, id: u32) -> Option<usize> {
        self.ws.docs.iter().position(|d| d.id as u32 & ID_MASK == id & ID_MASK)
    }

    /// The find bar control with the node id `id` (ids 11 to 23).
    fn find_button_of(&self, id: u32) -> Option<FindButton> {
        FIND_BUTTONS.iter().copied().find(|b| find_control(*b, self.find.replace).0 == id)
    }
}

/// The kind of node an id with an index belongs to (tab, link, ...).
fn kind_of(id: u32) -> u32 {
    id & !ID_MASK
}

/// The index carried by an id.
fn index_of(id: u32) -> usize {
    (id & ID_MASK) as usize
}

fn compare_button_of(id: u32) -> CompareButton {
    crate::app::chrome::COMPARE_ORDER[(id - COMPARE_BUTTON) as usize]
}

/// The status bar item with node id `id`, if it is one.
fn status_kind_of(id: u32) -> Option<StatusKind> {
    (STATUS_ITEM..STATUS_ITEM + STATUS_KINDS.len() as u32).contains(&id).then(|| STATUS_KINDS[(id - STATUS_ITEM) as usize])
}
