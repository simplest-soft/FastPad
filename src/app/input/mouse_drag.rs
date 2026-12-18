//! Mouse moves: drags (tabs, divider, scroll bars, selections), hover, column and auto-scroll.

use super::{Area, SelectMode};
use crate::app::compare::CompareButton;
use crate::app::find::FindButton;
use crate::app::logic;
use crate::app::logic::StatusKind;
use crate::app::paint::TEXT_PAD;
use crate::app::{App, TIMER_AUTOSCROLL};
use crate::editor::Selection;
use crate::editor::movement;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Which control the mouse is over, as painted (the shortcuts editor keeps its own).
#[derive(Clone, Copy, Default, PartialEq)]
struct HoverState {
    tab: Option<usize>,
    tab_close: Option<usize>,
    new_tab: bool,
    preview_button: bool,
    vscroll: bool,
    hscroll: bool,
    status: Option<StatusKind>,
    compare: Option<CompareButton>,
    find: Option<FindButton>,
    preview_link: Option<usize>,
}

impl HoverState {
    fn over(area: Area) -> HoverState {
        HoverState {
            tab: match area {
                Area::Tab(i) | Area::TabClose(i) => Some(i),
                _ => None,
            },
            tab_close: if let Area::TabClose(i) = area { Some(i) } else { None },
            new_tab: area == Area::NewTab,
            preview_button: area == Area::PreviewButton,
            vscroll: area == Area::VScroll,
            hscroll: area == Area::HScroll,
            status: if let Area::Status(k) = area { Some(k) } else { None },
            compare: if let Area::CompareButton(b) = area { Some(b) } else { None },
            find: if let Area::Find(b) = area { Some(b) } else { None },
            preview_link: if let Area::PreviewLink(i) = area { Some(i) } else { None },
        }
    }
}

impl App {
    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.mouse.pos = (x, y);
        if self.continue_drag(x, y) {
            return;
        }
        let area = self.area_at(x, y);
        self.set_shortcuts_hover(area);
        self.set_hover(HoverState::over(area));
        // Tooltip over an unknown key of settings.json.
        self.update_hover_tip(x, y, area == Area::Text);
        self.track_mouse_leave();
    }

    pub fn on_mouse_leave(&mut self) {
        self.mouse.tracking = false;
        self.clear_hover_tip();
        self.set_hover(HoverState::default());
        if self.keys.as_mut().and_then(|p| p.hover.take()).is_some() {
            self.invalidate();
        }
    }

    /// Continues the drag in progress, if any. Returns false when nothing is being dragged.
    fn continue_drag(&mut self, x: f32, y: f32) -> bool {
        if let Some((i, start_x, moved)) = self.mouse.drag_tab {
            self.drag_tab(i, start_x, moved, x);
        } else if self.mouse.dragging_divider {
            self.drag_divider(x);
        } else if self.mouse.dragging_compare_scroll {
            self.compare_scroll_to_y(y);
        } else if let Some(grab) = self.mouse.dragging_vscroll {
            self.drag_vscroll_thumb(y - grab);
        } else if let Some(grab) = self.mouse.dragging_hscroll {
            self.drag_hscroll_thumb(x - grab);
        } else if self.mouse.selecting {
            self.drag_selection(x, y);
        } else {
            return false;
        }
        true
    }

    /// Moves the dragged tab once the pointer has gone past a small threshold.
    fn drag_tab(&mut self, i: usize, start_x: f32, moved: bool, x: f32) {
        if !moved && (x - start_x).abs() <= 6.0 {
            return;
        }
        self.mouse.drag_tab = Some((i, start_x, true));
        let to = logic::drop_index(&self.geom.tabs, i, x);
        if to != i {
            self.ws.docs.move_tab(i, to);
            self.mouse.drag_tab = Some((to, x, true));
            self.schedule_checkpoint();
            self.invalidate();
        }
    }

    /// Resizes the Markdown preview.
    fn drag_divider(&mut self, x: f32) {
        let width = self.client.0;
        self.settings.markdown_preview_width = ((width - x) / width).clamp(0.15, 0.85);
        self.preview.invalidate();
        self.invalidate();
    }

    fn drag_vscroll_thumb(&mut self, thumb_top: f32) {
        let track = self.geom.vscroll;
        let total = self.max_scroll();
        let thumb = Self::vthumb(track, 0.0, total, self.visible_lines() as f64);
        let range = (track.h() - thumb.h()).max(1.0);
        let fraction = ((thumb_top - track.t) / range).clamp(0.0, 1.0) as f64;
        self.set_scroll((fraction * total).round());
    }

    fn drag_hscroll_thumb(&mut self, thumb_left: f32) {
        let Some(track) = self.geom.hscroll else { return };
        let content = self.view.max_width + TEXT_PAD * 2.0 + self.look.fonts.m.char_w * 4.0;
        let thumb = Self::hthumb(track, 0.0, content, self.geom.text.w());
        let range = (track.w() - thumb.w()).max(1.0);
        let fraction = ((thumb_left - track.l) / range).clamp(0.0, 1.0);
        self.set_scroll_x(fraction * (content - self.geom.text.w()).max(0.0));
    }

    /// Extends the selection; outside the text area, auto-scrolling takes over.
    fn drag_selection(&mut self, x: f32, y: f32) {
        self.extend_drag(x, y);
        let text = self.geom.text;
        let outside_rows = y < text.t || y > text.b;
        let outside_columns = !self.wrap_on() && (x < text.l || x > text.r);
        if outside_rows || outside_columns {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_AUTOSCROLL, 30, None);
            }
        }
    }

    fn set_shortcuts_hover(&mut self, area: Area) {
        let hover = if let Area::Keys(hit) = area { Some(hit) } else { None };
        if let Some(p) = self.keys.as_mut()
            && p.hover != hover
        {
            p.hover = hover;
            self.invalidate();
        }
    }

    fn hover(&self) -> HoverState {
        let m = &self.mouse;
        HoverState {
            tab: m.hover_tab,
            tab_close: m.hover_close,
            new_tab: m.hover_new_tab,
            preview_button: m.hover_preview_button,
            vscroll: m.hover_vscroll,
            hscroll: m.hover_hscroll,
            status: m.hover_status,
            compare: m.hover_compare,
            find: self.find.hover,
            preview_link: self.preview.hover_link,
        }
    }

    /// Stores the hover state, repainting when it changed.
    fn set_hover(&mut self, h: HoverState) {
        if self.hover() == h {
            return;
        }
        let m = &mut self.mouse;
        m.hover_tab = h.tab;
        m.hover_close = h.tab_close;
        m.hover_new_tab = h.new_tab;
        m.hover_preview_button = h.preview_button;
        m.hover_vscroll = h.vscroll;
        m.hover_hscroll = h.hscroll;
        m.hover_status = h.status;
        m.hover_compare = h.compare;
        self.find.hover = h.find;
        self.preview.hover_link = h.preview_link;
        self.invalidate();
    }

    /// Asks for WM_MOUSELEAVE, once per visit of the window.
    fn track_mouse_leave(&mut self) {
        if self.mouse.tracking {
            return;
        }
        self.mouse.tracking = true;
        let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
        unsafe {
            let _ = TrackMouseEvent(&mut tme);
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
