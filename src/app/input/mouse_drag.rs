//! Mouse moves: drags (tabs, divider, scroll bars, selections), hover, column and auto-scroll.

use super::{Area, SelectMode};
use crate::app::logic;
use crate::app::paint::TEXT_PAD;
use crate::app::{App, TIMER_AUTOSCROLL};
use crate::editor::Selection;
use crate::editor::movement;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.mouse.pos = (x, y);
        if let Some((i, sx, moved)) = self.mouse.drag_tab {
            if moved || (x - sx).abs() > 6.0 {
                self.mouse.drag_tab = Some((i, sx, true));
                let to = logic::drop_index(&self.geom.tabs, i, x);
                if to != i {
                    self.ws.docs.move_tab(i, to);
                    self.mouse.drag_tab = Some((to, x, true));
                    self.schedule_checkpoint();
                    self.invalidate();
                }
            }
            return;
        }
        if self.mouse.dragging_divider {
            let w = self.client.0;
            let frac = ((w - x) / w).clamp(0.15, 0.85);
            self.settings.markdown_preview_width = frac;
            self.preview.invalidate();
            self.invalidate();
            return;
        }
        if self.mouse.dragging_compare_scroll {
            self.compare_scroll_to_y(y);
            return;
        }
        if let Some(off) = self.mouse.dragging_vscroll {
            let track = self.geom.vscroll;
            let total = self.max_scroll();
            let visible = self.visible_lines() as f64;
            let thumb = Self::vthumb(track, 0.0, total, visible);
            let range = (track.h() - thumb.h()).max(1.0);
            let t = ((y - off - track.t) / range).clamp(0.0, 1.0) as f64;
            self.set_scroll((t * total).round());
            return;
        }
        if let Some(off) = self.mouse.dragging_hscroll {
            let Some(track) = self.geom.hscroll else { return };
            let content = self.view.max_width + TEXT_PAD * 2.0 + self.look.fonts.m.char_w * 4.0;
            let thumb = Self::hthumb(track, 0.0, content, self.geom.text.w());
            let range = (track.w() - thumb.w()).max(1.0);
            let t = ((x - off - track.l) / range).clamp(0.0, 1.0);
            self.set_scroll_x(t * (content - self.geom.text.w()).max(0.0));
            return;
        }
        if self.mouse.selecting {
            self.extend_drag(x, y);
            let t = self.geom.text;
            if y < t.t || y > t.b || (!self.wrap_on() && (x < t.l || x > t.r)) {
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_AUTOSCROLL, 30, None);
                }
            }
            return;
        }
        // Hover state.
        let area = self.area_at(x, y);
        let (ht, hc, hn, hv, hh, hs, hcmp, hf) = (
            match area {
                Area::Tab(i) | Area::TabClose(i) => Some(i),
                _ => None,
            },
            match area {
                Area::TabClose(i) => Some(i),
                _ => None,
            },
            area == Area::NewTab,
            area == Area::VScroll,
            area == Area::HScroll,
            match area {
                Area::Status(k) => Some(k),
                _ => None,
            },
            match area {
                Area::CompareButton(b) => Some(b),
                _ => None,
            },
            match area {
                Area::Find(b) => Some(b),
                _ => None,
            },
        );
        let hp = area == Area::PreviewButton;
        let hk = match area {
            Area::Keys(h) => Some(h),
            _ => None,
        };
        if let Some(p) = self.keys.as_mut()
            && p.hover != hk
        {
            p.hover = hk;
            self.invalidate();
        }
        let hl = match area {
            Area::PreviewLink(i) => Some(i),
            _ => None,
        };
        let m = &self.mouse;
        if (ht, hc, hn, hp, hv, hh, hs, hcmp, hf, hl)
            != (
                m.hover_tab,
                m.hover_close,
                m.hover_new_tab,
                m.hover_preview_button,
                m.hover_vscroll,
                m.hover_hscroll,
                m.hover_status,
                m.hover_compare,
                self.find.hover,
                self.preview.hover_link,
            )
        {
            self.mouse.hover_tab = ht;
            self.mouse.hover_close = hc;
            self.mouse.hover_new_tab = hn;
            self.mouse.hover_preview_button = hp;
            self.mouse.hover_vscroll = hv;
            self.mouse.hover_hscroll = hh;
            self.mouse.hover_status = hs;
            self.mouse.hover_compare = hcmp;
            self.find.hover = hf;
            self.preview.hover_link = hl;
            self.invalidate();
        }
        // Tooltip over an unknown key of settings.json.
        self.update_hover_tip(x, y, area == Area::Text);
        if !self.mouse.tracking {
            self.mouse.tracking = true;
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
        }
    }

    pub fn on_mouse_leave(&mut self) {
        self.mouse.tracking = false;
        self.clear_hover_tip();
        let m = &mut self.mouse;
        let had = m.hover_tab.is_some()
            || m.hover_close.is_some()
            || m.hover_new_tab
            || m.hover_preview_button
            || m.hover_vscroll
            || m.hover_hscroll
            || m.hover_status.is_some()
            || m.hover_compare.is_some()
            || self.find.hover.is_some()
            || self.preview.hover_link.is_some();
        m.hover_tab = None;
        m.hover_close = None;
        m.hover_new_tab = false;
        m.hover_preview_button = false;
        m.hover_vscroll = false;
        m.hover_hscroll = false;
        m.hover_status = None;
        m.hover_compare = None;
        self.find.hover = None;
        self.preview.hover_link = None;
        let had_keys = self.keys.as_mut().and_then(|p| p.hover.take()).is_some();
        if had || had_keys {
            self.invalidate();
        }
    }

    /// Display column under `x` in the text area (past the end of a line too).
    pub(super) fn column_at_x(&self, x: f32) -> usize {
        let m = self.look.fonts.m;
        let sx = if self.wrap_on() { 0.0 } else { self.doc().view.scroll_x };
        ((x - self.geom.text.l - TEXT_PAD + sx) / m.char_w).round().max(0.0) as usize
    }

    fn extend_column(&mut self, x: f32, y: f32) {
        let p = self.pos_at_point(x, y);
        let tw = self.doc().editor.tab_width;
        let (al, ac) = self.mouse.column_anchor;
        let col = self.column_at_x(x);
        let e = &self.doc().editor;
        let line = e.line_of(p);
        let (l0, l1) = (al.min(line), al.max(line));
        let mut sels: Vec<Selection> =
            (l0..=l1).map(|l| Selection::new(movement::pos_at_display_col(&e.rope, l, ac, tw), movement::pos_at_display_col(&e.rope, l, col, tw))).collect();
        // The line under the mouse holds the primary selection.
        if line < al {
            sels.reverse();
        }
        let n = sels.len() - 1;
        if e.selections() != sels.as_slice() {
            self.doc_mut().editor.set_selections_with_primary(sels, n);
            self.after_move();
        }
    }

    pub(super) fn extend_drag(&mut self, x: f32, y: f32) {
        if self.mouse.select_mode == SelectMode::Column {
            self.extend_column(x, y);
            return;
        }
        let p = self.pos_at_point(x, y);
        let (oa, ob) = self.mouse.select_origin;
        let e = &self.doc().editor;
        let sel = match self.mouse.select_mode {
            SelectMode::Char => Selection::new(oa, p),
            SelectMode::Word => {
                let (wa, wb) = movement::word_at(&e.rope, p);
                if p < oa { Selection::new(ob, wa) } else { Selection::new(oa, wb.max(ob)) }
            }
            SelectMode::Line => {
                let l = e.line_of(p);
                let (la, lb) = (e.line_start(l), e.line_full_end(l));
                if la < oa { Selection::new(ob, la) } else { Selection::new(oa, lb.max(ob)) }
            }
            SelectMode::Column => unreachable!("handled by extend_column"),
        };
        let mut sels = e.selections().to_vec();
        let k = self.mouse.drag_sel.min(sels.len() - 1);
        if sels[k] != sel {
            sels[k] = sel;
            self.doc_mut().editor.set_selections_with_primary(sels, k);
            self.after_move();
        }
    }

    pub fn on_autoscroll(&mut self) {
        if !self.mouse.selecting {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_AUTOSCROLL);
            }
            return;
        }
        let (x, y) = self.mouse.pos;
        let t = self.geom.text;
        let m = self.look.fonts.m;
        let mut moved = false;
        if y < t.t {
            self.scroll_by_lines(-(((t.t - y) / m.line_h).ceil() as f64).min(10.0));
            moved = true;
        } else if y > t.b {
            self.scroll_by_lines((((y - t.b) / m.line_h).ceil() as f64).min(10.0));
            moved = true;
        }
        if !self.wrap_on() {
            let sx = self.doc().view.scroll_x;
            if x < t.l && sx > 0.0 {
                self.set_scroll_x(sx - m.char_w * 4.0);
                moved = true;
            } else if x > t.r {
                self.set_scroll_x(sx + m.char_w * 4.0);
                moved = true;
            }
        }
        if moved {
            // Lay out the new position before mapping the pointer.
            self.render();
            self.extend_drag(x.clamp(t.l, t.r - 1.0), y.clamp(t.t, t.b - 1.0));
        } else {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_AUTOSCROLL);
            }
        }
    }
}
