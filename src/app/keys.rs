//! The keyboard shortcuts editor (F1): every command with its id and shortcut, a filter, and
//! changing, removing or resetting a shortcut. Changes are written to settings.json at once.

use super::App;
use super::textinput::{InputEvent, TextInput};
use crate::shortcuts::{self, Command, KeyChord, Keymap};
use crate::ui::gfx::RectF;
use std::collections::BTreeMap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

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
        let (selected, recording) = (p.selected, p.recording);
        let chord = KeyChord::new(ctrl, shift, alt, vk);
        if let Some(cmd) = recording {
            if chord == KeyChord::new(false, false, false, VK_ESCAPE.0) {
                self.panel().recording = None;
                self.invalidate();
                return true;
            }
            match shortcuts::unusable_reason(chord) {
                Some(why) => self.keys_message(format!("{}: {why}", chord.display()), true),
                None => {
                    self.panel().recording = None;
                    let r = shortcuts::assign(&self.settings.shortcuts, cmd, Some(chord));
                    self.keys_save(cmd, r);
                }
            }
            return true;
        }
        // Shortcuts of other commands still work (they close the panel), except the editing
        // keys, which belong to the filter field.
        if shortcuts::unusable_reason(chord).is_none()
            && let Some(c) = self.keymap.lookup(chord)
            && !matches!(c, Command::Cut | Command::Copy | Command::Paste | Command::SelectAll | Command::Undo | Command::Redo)
        {
            self.exec(c);
            return true;
        }
        let page = self.keys_rows_visible() as isize;
        let sel = selected as isize;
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
            VK_ESCAPE => {
                if self.keys.as_ref().is_some_and(|p| !p.filter.text().is_empty()) {
                    self.keys_filter_edit(
                        |f, _| {
                            f.set_text("");
                            InputEvent::Changed
                        },
                        (),
                    );
                } else {
                    self.close_shortcuts();
                }
            }
            _ => {
                let hwnd = self.hwnd;
                self.keys_filter_edit(|f, _| f.key(hwnd, vk, ctrl, shift), ());
            }
        }
        self.invalidate();
        true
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

    pub(super) fn paint_keys(&mut self) {
        let g = self.geom.content;
        let mut p = self.keys.take().unwrap();
        let list = p.visible(&self.keymap);
        let ui = self.look.fonts.ui.clone();
        let bold = self.look.fonts.ui_bold.clone();
        let lh = self.look.fonts.ui_m.line_h;
        // Sizes follow the Windows "Text size" setting.
        let u = self.ui_scale();
        let (header_h, cols_h, row_h, footer_h) = (HEADER_H * u, COLS_H * u, ROW_H * u, FOOTER_H * u);
        let mut hits = Vec::new();
        self.surface.fill(g, self.look.pal.bg);
        // Header: title, filter, count, close.
        let hdr = RectF::new(g.l, g.t, g.r, g.t + header_h);
        self.surface.fill(hdr, self.look.pal.chrome_bg);
        let ty = hdr.t + (header_h - lh) / 2.0;
        let title_w = self.text_at("Keyboard Shortcuts", &bold, g.l + 16.0, ty, 300.0, self.look.pal.fg);
        let close = RectF::xywh(hdr.r - 40.0, hdr.t + 10.0, 28.0, 28.0);
        let close_hover = p.hover == Some(KeysHit::Close);
        self.paint_button(close, "", false, close_hover);
        self.draw_x(close, self.look.pal.fg, if close_hover { self.look.pal.button_hover } else { self.look.pal.button_bg });
        hits.push((close, KeysHit::Close));
        let fl = g.l + 16.0 + title_w + 24.0;
        let field = RectF::new(fl, hdr.t + 10.0, (fl + 360.0).min(close.l - 170.0).max(fl + 80.0), hdr.t + 38.0);
        self.paint_field(field, &p.filter, true, super::a11y::KEYS_FILTER);
        if p.filter.text().is_empty() {
            self.text_at("Filter by name, id or shortcut", &ui, field.l + 7.0, field.t + (field.h() - lh) / 2.0, field.w() - 12.0, self.look.pal.muted);
        }
        hits.push((field, KeysHit::Filter));
        let count = if list.len() == Command::ALL.len() { format!("{} commands", list.len()) } else { format!("{} of {} commands", list.len(), Command::ALL.len()) };
        self.text_at(&count, &ui, field.r + 12.0, ty, close.l - field.r - 20.0, self.look.pal.muted);
        // Columns.
        let w = g.w();
        let (x_label, x_id, x_key) = (g.l + 16.0, g.l + (w * 0.30).max(200.0), g.l + (w * 0.56).max(400.0));
        let cols = RectF::new(g.l, hdr.b, g.r, hdr.b + cols_h);
        self.surface.fill(RectF::new(g.l, cols.b - 1.0, g.r, cols.b), self.look.pal.border);
        let cy = cols.t + (cols_h - lh) / 2.0;
        for (x, t) in [(x_label, "Command"), (x_id, "Id"), (x_key, "Shortcut")] {
            self.text_at(t, &ui, x, cy, 200.0, self.look.pal.muted);
        }
        // Rows.
        let body = RectF::new(g.l, cols.b, g.r, g.b - footer_h);
        let rows = ((body.h() / row_h).floor().max(1.0)) as usize;
        p.scroll = p.scroll.min(list.len().saturating_sub(rows));
        let mut row_hits = Vec::new();
        self.surface.push_clip(body);
        for (k, i) in (p.scroll..list.len().min(p.scroll + rows)).enumerate() {
            let cmd = list[i];
            let r = RectF::new(g.l, body.t + k as f32 * row_h, g.r, body.t + (k + 1) as f32 * row_h);
            if i == p.selected {
                self.surface.fill(r, self.look.pal.selection_inactive);
            }
            let y = r.t + (row_h - lh) / 2.0;
            self.text_at(&cmd.plain_label(), &ui, x_label, y, x_id - x_label - 12.0, self.look.pal.fg);
            self.text_at(cmd.id(), &ui, x_id, y, x_key - x_id - 12.0, self.look.pal.muted);
            // Buttons on the selected row (right to left); the shortcut gets the room left.
            let mut bx = r.r - 16.0;
            if i == p.selected {
                let bound = self.keymap.chord_for(cmd).is_some();
                let changed = self.keymap.is_changed(cmd);
                for (label, hit, show) in [("Reset", KeysHit::Reset(i), changed), ("Remove", KeysHit::Remove(i), bound), ("Change", KeysHit::Change(i), true)] {
                    if !show {
                        continue;
                    }
                    let bw = self.text_width(label, &ui) + 18.0;
                    bx -= bw;
                    let br = RectF::xywh(bx, r.t + 3.0, bw, row_h - 6.0);
                    self.paint_button(br, label, false, p.hover == Some(hit));
                    hits.push((br, hit));
                    bx -= 6.0;
                }
            }
            let key_w = (bx - x_key - 12.0).max(60.0);
            if p.recording == Some(cmd) {
                self.text_at("Press the new shortcut", &bold, x_key, y, key_w, self.look.pal.accent);
            } else {
                let keys = self.keymap.display_for(cmd);
                let kw = if keys.is_empty() { 0.0 } else { self.text_at(&keys, &bold, x_key, y, key_w, self.look.pal.fg) + 10.0 };
                if self.keymap.is_changed(cmd) {
                    let d = KeyChord::parse(cmd.default_keys()).map(|k| k.display()).unwrap_or_else(|| "none".into());
                    self.text_at(&format!("(default: {d})"), &ui, x_key + kw, y, key_w - kw, self.look.pal.muted);
                }
            }
            row_hits.push((r, KeysHit::Row(i)));
        }
        self.surface.pop_clip();
        hits.extend(row_hits);
        // Scroll position.
        if list.len() > rows {
            let th = (body.h() * rows as f32 / list.len() as f32).max(20.0);
            let tt = body.t + (body.h() - th) * p.scroll as f32 / (list.len() - rows) as f32;
            self.surface.fill(RectF::xywh(g.r - 6.0, tt, 4.0, th), self.look.pal.scroll_thumb);
        }
        // Footer: the last change, or the keys.
        let foot = RectF::new(g.l, g.b - footer_h, g.r, g.b);
        self.surface.fill(foot, self.look.pal.chrome_bg);
        self.surface.fill(RectF::new(g.l, foot.t, g.r, foot.t + 1.0), self.look.pal.border);
        let fy = foot.t + (footer_h - lh) / 2.0;
        let (text, color) = match (&p.message, p.recording) {
            (Some((m, true)), _) => (m.clone(), self.look.pal.error),
            (_, Some(cmd)) => (format!("Press the new shortcut for {}, or Esc to cancel.", cmd.plain_label()), self.look.pal.accent),
            (Some((m, false)), None) => (format!("{m}. Saved to settings.json."), self.look.pal.fg),
            (None, None) => ("Enter or double-click: change    Shift+Delete: remove    Shift+Backspace: reset to default    Esc: close".to_string(), self.look.pal.muted),
        };
        self.text_at(&text, &ui, g.l + 16.0, fy, g.w() - 32.0, color);
        p.hits = hits;
        self.keys = Some(p);
    }
}
