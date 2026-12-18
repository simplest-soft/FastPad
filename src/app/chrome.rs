//! Keyboard focus outside the text: the tab strip, the status bar, and the compare view's sides
//! and toolbar. F6 reaches the tab strip and the status bar; Tab moves within the compare view.

use super::compare::CompareButton;
use super::logic::StatusKind;
use super::{App, Focus};
use crate::shortcuts::{Command, KeyChord};
use crate::ui::gfx::RectF;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// The compare view's toolbar, in Tab order (after the two sides).
pub const COMPARE_ORDER: [CompareButton; 6] =
    [CompareButton::IgnoreWs, CompareButton::IgnoreCase, CompareButton::Prev, CompareButton::Next, CompareButton::Refresh, CompareButton::Close];

impl App {
    /// Items of the tab strip: each tab, then New tab, then the preview toggle when shown.
    pub fn tab_strip_len(&self) -> usize {
        self.ws.docs.len() + 1 + usize::from(self.geom.preview_button.is_some())
    }

    /// Clickable status-bar items, left to right.
    pub fn status_targets(&self) -> Vec<StatusKind> {
        let mut v: Vec<(f32, StatusKind)> = self.geom.status_hits.iter().map(|(r, k)| (r.l, *k)).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|(_, k)| k).collect()
    }

    /// Where a chrome focus is on screen (tab strip item, status item, compare button or side).
    pub fn chrome_focus_rect(&self) -> Option<RectF> {
        let g = &self.geom;
        match self.focus {
            Focus::TabStrip(i) if i < self.ws.docs.len() => g.tabs.get(i).map(|t| RectF::new(t.x, g.tab_bar.t + 4.0, t.x + t.w - 1.0, g.tab_bar.b)),
            Focus::TabStrip(i) if i == self.ws.docs.len() => Some(g.new_tab),
            Focus::TabStrip(_) => g.preview_button,
            Focus::Status(k) => g.status_hits.iter().find(|(_, x)| *x == k).map(|(r, _)| *r),
            Focus::CompareButton(b) => self.compare.as_ref()?.hits.iter().find(|(_, x)| *x == b).map(|(r, _)| *r),
            Focus::CompareRight => Some(self.compare.as_ref()?.panes[1]),
            Focus::Editor if self.compare.is_some() => Some(self.compare.as_ref()?.panes[0]),
            _ => None,
        }
    }

    /// Keeps the focus valid after the UI changed (a tab closed, the compare view closed...).
    pub fn fix_focus(&mut self) {
        let ok = match self.focus {
            Focus::Preview => self.geom.preview.is_some() && self.keys.is_none(),
            Focus::FindButton(_) => self.find.bar_height() > 0.0,
            Focus::TabStrip(i) => {
                if i >= self.tab_strip_len() {
                    self.focus = Focus::TabStrip(self.tab_strip_len() - 1);
                }
                true
            }
            Focus::Status(k) => self.geom.status.is_some() && self.status_targets().contains(&k),
            Focus::CompareRight | Focus::CompareButton(_) => self.compare.is_some(),
            _ => true,
        };
        if !ok {
            self.focus = Focus::Editor;
        }
    }

    /// Keys while the tab strip, a status item or a compare control has focus. `None` lets the
    /// normal handling continue.
    pub fn chrome_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> Option<bool> {
        let k = VIRTUAL_KEY(vk);
        let plain = !ctrl && !alt;
        let mine =
            matches!(self.focus, Focus::TabStrip(_) | Focus::Status(_) | Focus::CompareRight | Focus::CompareButton(_)) || (self.focus == Focus::Editor && self.compare.is_some());
        if !mine {
            return None;
        }
        let handled = match self.focus {
            Focus::TabStrip(i) if plain => self.tab_strip_key(i, k, shift),
            Focus::Status(kind) if plain => self.status_key(kind, k, shift),
            Focus::Editor | Focus::CompareRight | Focus::CompareButton(_) if plain && self.compare.is_some() => self.compare_focus_key(k, shift),
            Focus::Editor => return None,
            _ => false,
        };
        if handled {
            self.invalidate();
            return Some(true);
        }
        match self.focus {
            // The sides scroll with the compare view's own keys.
            Focus::Editor | Focus::CompareRight => None,
            _ => {
                // Commands still work; editing keys never reach the hidden caret.
                if let Some(c) = self.keymap.lookup(KeyChord::new(ctrl, shift, alt, vk)) {
                    self.exec(c);
                    return Some(true);
                }
                Some(false)
            }
        }
    }

    fn tab_strip_key(&mut self, i: usize, k: VIRTUAL_KEY, shift: bool) -> bool {
        let n = self.tab_strip_len();
        let docs = self.ws.docs.len();
        let to = match k {
            VK_LEFT | VK_UP => Some((i + n - 1) % n),
            VK_RIGHT | VK_DOWN => Some((i + 1) % n),
            VK_TAB if shift => Some((i + n - 1) % n),
            VK_TAB => Some((i + 1) % n),
            VK_HOME => Some(0),
            VK_END => Some(n - 1),
            _ => None,
        };
        if let Some(to) = to {
            self.focus = Focus::TabStrip(to);
            return true;
        }
        match k {
            VK_RETURN | VK_SPACE if i < docs => self.activate(i),
            VK_RETURN | VK_SPACE if i == docs => {
                self.exec(Command::NewTab);
                self.focus = Focus::Editor;
            }
            VK_RETURN | VK_SPACE => self.toggle_preview(),
            VK_DELETE if i < docs => {
                self.close_tab(i);
            }
            VK_ESCAPE => self.focus = Focus::Editor,
            _ => return false,
        }
        true
    }

    fn status_key(&mut self, kind: StatusKind, k: VIRTUAL_KEY, shift: bool) -> bool {
        let t = self.status_targets();
        let n = t.len().max(1);
        let i = t.iter().position(|&x| x == kind).unwrap_or(0);
        let to = match k {
            VK_LEFT | VK_UP => Some((i + n - 1) % n),
            VK_RIGHT | VK_DOWN => Some((i + 1) % n),
            VK_TAB if shift => Some((i + n - 1) % n),
            VK_TAB => Some((i + 1) % n),
            VK_HOME => Some(0),
            VK_END => Some(n - 1),
            _ => None,
        };
        match (to, k) {
            (Some(to), _) => {
                if let Some(&x) = t.get(to) {
                    self.focus = Focus::Status(x);
                }
            }
            (None, VK_RETURN | VK_SPACE) => self.status_click(kind),
            (None, VK_ESCAPE) => self.focus = Focus::Editor,
            _ => return false,
        }
        true
    }

    /// Tab order of the compare view: left side, right side, then the toolbar.
    fn compare_focus_key(&mut self, k: VIRTUAL_KEY, shift: bool) -> bool {
        let order: Vec<Focus> = [Focus::Editor, Focus::CompareRight].into_iter().chain(COMPARE_ORDER.iter().map(|&b| Focus::CompareButton(b))).collect();
        match k {
            VK_TAB => {
                let n = order.len();
                let i = order.iter().position(|&f| f == self.focus).unwrap_or(0);
                self.focus = order[if shift { (i + n - 1) % n } else { (i + 1) % n }];
                true
            }
            VK_RETURN | VK_SPACE => {
                let Focus::CompareButton(b) = self.focus else { return false };
                self.compare_button(b);
                if self.compare.is_none() {
                    self.focus = Focus::Editor;
                }
                true
            }
            VK_ESCAPE if self.focus != Focus::Editor => {
                // First back to the left side, then (a second Esc) out of the comparison.
                self.focus = Focus::Editor;
                true
            }
            _ => false,
        }
    }

    /// F6 regions: the editor (or comparison), the find bar, the preview, the tab strip and the
    /// status bar.
    pub fn f6_regions(&self) -> Vec<Focus> {
        let mut r = vec![Focus::Editor];
        if self.compare.is_none() {
            if self.find.bar_height() > 0.0 {
                r.push(if self.find.goto.is_some() { Focus::Goto } else { Focus::Find });
            }
            if self.geom.preview.is_some() {
                r.push(Focus::Preview);
            }
        }
        r.push(Focus::TabStrip(self.ws.docs.active()));
        if self.geom.status.is_some()
            && let Some(&k) = self.status_targets().first()
        {
            r.push(Focus::Status(k));
        }
        r
    }

    /// The F6 region the focus is in.
    pub fn region_of(&self, f: Focus) -> usize {
        let regions = self.f6_regions();
        let same = |r: &Focus| match (r, f) {
            (Focus::Find | Focus::Goto, Focus::Find | Focus::Replace | Focus::Goto | Focus::FindButton(_)) => true,
            (Focus::TabStrip(_), Focus::TabStrip(_)) => true,
            (Focus::Status(_), Focus::Status(_)) => true,
            (Focus::Editor, Focus::CompareRight | Focus::CompareButton(_)) => true,
            (a, b) => *a == b,
        };
        regions.iter().position(same).unwrap_or(0)
    }
}
