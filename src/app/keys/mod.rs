//! The keyboard shortcuts editor (F1): every command with its id and shortcut, a filter, and
//! changing, removing or resetting a shortcut. Changes are written to settings.json at once.

use super::App;
use super::textinput::{InputEvent, TextInput};
use crate::shortcuts::{self, Command, KeyChord, Keymap};
use crate::ui::gfx::RectF;
use std::collections::BTreeMap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

mod paint;

pub const HEADER_H: f32 = 48.0;
pub const COLS_H: f32 = 26.0;
pub const ROW_H: f32 = 28.0;
pub const FOOTER_H: f32 = 30.0;

/// Clickable parts of the panel. Row numbers index the filtered list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeysHit {
    Filter,
    Close,
    Row(usize),
    Change(usize),
    Remove(usize),
    Reset(usize),
    Body,
}

#[derive(Default)]
pub struct KeysPanel {
    pub filter: TextInput,
    /// Selected row of the filtered list.
    pub selected: usize,
    /// First row shown.
    pub scroll: usize,
    /// The command waiting for its new shortcut.
    pub recording: Option<Command>,
    /// The last change or problem (text, is an error).
    pub message: Option<(String, bool)>,
    pub hits: Vec<(RectF, KeysHit)>,
    pub hover: Option<KeysHit>,
}

impl KeysPanel {
    /// Commands whose name, id or shortcut contains the filter (ignoring case), in menu order.
    pub fn visible(&self, km: &Keymap) -> Vec<Command> {
        let f = self.filter.text().trim().to_lowercase();
        Command::ALL
            .iter()
            .copied()
            .filter(|&c| f.is_empty() || c.plain_label().to_lowercase().contains(&f) || c.id().contains(&f) || km.display_for(c).to_lowercase().contains(&f))
            .collect()
    }
}

/// Commands whose keys edit the filter field while the panel is open.
fn is_filter_editing_command(c: Command) -> bool {
    matches!(c, Command::Cut | Command::Copy | Command::Paste | Command::SelectAll | Command::Undo | Command::Redo)
}

/// Settings value for a set of overrides.
fn overrides_value(ov: &BTreeMap<String, String>) -> serde_json::Value {
    serde_json::Value::Object(ov.iter().map(|(k, v)| (k.clone(), serde_json::Value::from(v.as_str()))).collect())
}

impl App {
    /// F1: opens the shortcuts editor, or closes it when it is open.
    pub fn toggle_shortcuts(&mut self) {
        if self.keys.is_some() {
            self.close_shortcuts();
            return;
        }
        if self.find.open || self.find.goto.is_some() {
            self.close_find();
        }
        self.keys = Some(KeysPanel::default());
        self.invalidate();
    }

    pub fn close_shortcuts(&mut self) {
        self.keys = None;
        self.row_memo = None;
        self.invalidate();
    }

    /// Rows that fit in the list.
    pub fn keys_rows_visible(&self) -> usize {
        let u = self.ui_scale();
        ((self.geom.content.h() - (HEADER_H + COLS_H + FOOTER_H) * u) / (ROW_H * u)).floor().max(1.0) as usize
    }

    fn keys_visible(&self) -> Vec<Command> {
        self.keys.as_ref().map(|p| p.visible(&self.keymap)).unwrap_or_default()
    }

    /// Selects row `i` (clamped) and scrolls it into view.
    fn keys_select(&mut self, i: isize) {
        let n = self.keys_visible().len();
        let rows = self.keys_rows_visible();
        let p = self.panel();
        p.selected = i.clamp(0, n.saturating_sub(1) as isize) as usize;
        if p.selected < p.scroll {
            p.scroll = p.selected;
        } else if p.selected >= p.scroll + rows {
            p.scroll = p.selected + 1 - rows;
        }
        self.invalidate();
    }

    /// The open panel (the helpers below run only while it is open).
    fn panel(&mut self) -> &mut KeysPanel {
        self.keys.as_mut().expect("shortcuts panel is open")
    }

    fn keys_start_recording(&mut self, row: usize) {
        let cmd = self.keys_visible().get(row).copied();
        self.keys_select(row as isize);
        let p = self.panel();
        p.recording = cmd;
        p.message = None;
    }

    fn keys_message(&mut self, text: String, error: bool) {
        self.panel().message = Some((text, error));
        self.invalidate();
    }

    /// Saves new overrides to settings.json, applies them and reports the change.
    fn keys_save(&mut self, cmd: Command, (ov, taken): (BTreeMap<String, String>, Option<Command>)) {
        self.save_setting("shortcuts", overrides_value(&ov));
        let mut s = self.settings.clone();
        s.shortcuts = ov;
        self.apply_settings(s);
        let now = self.keymap.display_for(cmd);
        let mut msg = format!("{}: {}", cmd.plain_label(), if now.is_empty() { "no shortcut".to_string() } else { now });
        if let Some(o) = taken {
            msg.push_str(&format!(" (taken from \"{}\", which now has no shortcut)", o.plain_label()));
        }
        self.keys_message(msg, false);
    }

    fn keys_set(&mut self, row: usize, chord: Option<KeyChord>) {
        if let Some(cmd) = self.keys_visible().get(row).copied() {
            let r = shortcuts::assign(&self.settings.shortcuts, cmd, chord);
            self.keys_save(cmd, r);
        }
    }

    fn keys_reset(&mut self, row: usize) {
        if let Some(cmd) = self.keys_visible().get(row).copied() {
            let r = shortcuts::reset(&self.settings.shortcuts, cmd);
            self.keys_save(cmd, r);
        }
    }

    /// A key while the panel is open (it takes every key).
    pub fn keys_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        let Some(p) = self.keys.as_ref() else { return false };
        let chord = KeyChord::new(ctrl, shift, alt, vk);
        if let Some(cmd) = p.recording {
            self.keys_record(cmd, chord);
        } else if !self.run_shortcut_from_panel(chord) {
            self.keys_panel_key(chord);
            self.invalidate();
        }
        true
    }

    /// While recording: Escape cancels, a usable chord becomes `cmd`'s shortcut.
    fn keys_record(&mut self, cmd: Command, chord: KeyChord) {
        if chord == KeyChord::new(false, false, false, VK_ESCAPE.0) {
            self.panel().recording = None;
            self.invalidate();
            return;
        }
        match shortcuts::unusable_reason(chord) {
            Some(why) => self.keys_message(format!("{}: {why}", chord.display()), true),
            None => {
                self.panel().recording = None;
                let r = shortcuts::assign(&self.settings.shortcuts, cmd, Some(chord));
                self.keys_save(cmd, r);
            }
        }
    }

    /// Shortcuts of other commands still work (they close the panel), except the editing
    /// keys, which belong to the filter field.
    fn run_shortcut_from_panel(&mut self, chord: KeyChord) -> bool {
        if shortcuts::unusable_reason(chord).is_some() {
            return false;
        }
        match self.keymap.lookup(chord) {
            Some(c) if !is_filter_editing_command(c) => {
                self.exec(c);
                true
            }
            _ => false,
        }
    }

    /// List navigation, the row actions, Escape, and otherwise typing in the filter.
    fn keys_panel_key(&mut self, chord: KeyChord) {
        let KeyChord { ctrl, shift, vk, .. } = chord;
        let selected = self.panel().selected;
        let (page, sel) = (self.keys_rows_visible() as isize, selected as isize);
        match VIRTUAL_KEY(vk) {
            VK_UP => self.keys_select(sel - 1),
            VK_DOWN => self.keys_select(sel + 1),
            VK_PRIOR => self.keys_select(sel - page),
            VK_NEXT => self.keys_select(sel + page),
            VK_HOME if ctrl => self.keys_select(0),
            VK_END if ctrl => self.keys_select(isize::MAX),
            VK_RETURN => self.keys_start_recording(selected),
            VK_DELETE if shift && !ctrl => self.keys_set(selected, None),
            VK_BACK if shift && !ctrl => self.keys_reset(selected),
            VK_ESCAPE => self.keys_escape(),
            _ => {
                let hwnd = self.hwnd;
                self.keys_filter_edit(|f, _| f.key(hwnd, vk, ctrl, shift), ());
            }
        }
    }

    /// Escape clears the filter, or closes the panel when the filter is empty.
    fn keys_escape(&mut self) {
        if self.panel().filter.text().is_empty() {
            self.close_shortcuts();
            return;
        }
        let clear = |f: &mut TextInput, _| {
            f.set_text("");
            InputEvent::Changed
        };
        self.keys_filter_edit(clear, ());
    }

    /// Typed text goes to the filter (and is ignored while waiting for a shortcut).
    pub fn keys_char(&mut self, c: char) {
        if self.keys.as_ref().is_some_and(|p| p.recording.is_none()) {
            self.keys_filter_edit(|f, c| f.char(c), c);
        }
    }

    fn keys_filter_edit<A>(&mut self, f: impl FnOnce(&mut TextInput, A) -> InputEvent, arg: A) {
        let p = self.panel();
        if let InputEvent::Changed = f(&mut p.filter, arg) {
            p.selected = 0;
            p.scroll = 0;
            p.message = None;
        }
        self.invalidate();
    }

    pub fn keys_mouse_down(&mut self, hit: KeysHit, double: bool) {
        if let Some(p) = self.keys.as_mut()
            && !matches!(hit, KeysHit::Change(_))
        {
            p.recording = None;
        }
        match hit {
            KeysHit::Close => self.close_shortcuts(),
            KeysHit::Row(i) if double => self.keys_start_recording(i),
            KeysHit::Row(i) => self.keys_select(i as isize),
            KeysHit::Change(i) => self.keys_start_recording(i),
            KeysHit::Remove(i) => self.keys_set(i, None),
            KeysHit::Reset(i) => self.keys_reset(i),
            KeysHit::Filter | KeysHit::Body => {}
        }
        self.invalidate();
    }

    /// Wheel over the panel: three rows per notch.
    pub fn keys_wheel(&mut self, steps: f64) {
        let n = self.keys_visible().len();
        let max = n.saturating_sub(self.keys_rows_visible()) as f64;
        let p = self.panel();
        p.scroll = (p.scroll as f64 - (steps * 3.0).round()).clamp(0.0, max) as usize;
        self.invalidate();
    }
}
