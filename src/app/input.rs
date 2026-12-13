//! Mouse and keyboard input. `area_at` is shared by clicks, hover and the cursor shape.

use super::compare::CompareButton;
use super::find::FindButton;
use super::logic::{self, StatusKind};
use super::paint::TEXT_PAD;
use super::{App, Focus, TIMER_AUTOSCROLL};
use crate::editor::movement::{self, Motion};
use crate::editor::{EditKind, Selection};
use crate::platform;
use crate::shortcuts::{Command, KeyChord};
use crate::ui::editor_view::long_cols;
use crate::ui::gfx::RectF;
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SelectMode {
    #[default]
    Char,
    Word,
    Line,
    /// Alt+drag: a rectangle of text, one selection per line.
    Column,
}

#[derive(Default)]
pub struct MouseState {
    pub selecting: bool,
    /// Last caret position reported to the IME (device pixels).
    pub ime_pos: Option<(i32, i32)>,
    /// Column selection anchor: (line, display column).
    pub column_anchor: (usize, usize),
    pub select_mode: SelectMode,
    /// Range selected by the initial double/triple click (kept while dragging).
    pub select_origin: (usize, usize),
    /// Index of the selection being dragged.
    pub drag_sel: usize,
    pub dragging_divider: bool,
    pub dragging_vscroll: Option<f32>,
    pub dragging_hscroll: Option<f32>,
    pub dragging_compare_scroll: bool,
    pub drag_tab: Option<(usize, f32, bool)>,
    pub hover_tab: Option<usize>,
    pub hover_close: Option<usize>,
    pub hover_new_tab: bool,
    pub hover_preview_button: bool,
    pub hover_vscroll: bool,
    pub hover_hscroll: bool,
    pub hover_status: Option<StatusKind>,
    pub hover_compare: Option<CompareButton>,
    pub last_click: Option<(Instant, f32, f32, u32)>,
    pub pos: (f32, f32),
    pub tracking: bool,
    pub high_surrogate: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Area {
    None,
    Tab(usize),
    TabClose(usize),
    NewTab,
    PreviewButton,
    TabStrip,
    Find(FindButton),
    FindBar,
    Text,
    Gutter,
    VScroll,
    HScroll,
    Divider,
    PreviewLink(usize),
    Preview,
    Status(StatusKind),
    StatusBar,
    CompareButton(CompareButton),
    CompareScroll,
    Keys(super::keys::KeysHit),
    Compare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

impl App {
    /// What is under (x, y). Small targets are tested before large areas.
    pub fn area_at(&self, x: f32, y: f32) -> Area {
        let g = &self.geom;
        if g.tab_bar.contains(x, y) {
            for (i, r) in g.tab_close.iter().enumerate() {
                if !r.is_empty() && r.contains(x, y) {
                    return Area::TabClose(i);
                }
            }
            if g.new_tab.contains(x, y) {
                return Area::NewTab;
            }
            if let Some(pb) = g.preview_button
                && pb.contains(x, y)
            {
                return Area::PreviewButton;
            }
            if let Some(i) = logic::tab_at(&g.tabs, x)
                && x < g.tab_bar.r - logic::NEW_TAB_W - if g.preview_button.is_some() { logic::PREVIEW_BUTTON_W } else { 0.0 }
            {
                return Area::Tab(i);
            }
            return Area::TabStrip;
        }
        if let Some(p) = &self.keys
            && g.content.contains(x, y)
        {
            let hit = p.hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h);
            return Area::Keys(hit.unwrap_or(super::keys::KeysHit::Body));
        }
        if let Some(fb) = g.find_bar
            && fb.contains(x, y)
        {
            for (r, b) in &self.find.hits {
                if r.contains(x, y) {
                    return Area::Find(*b);
                }
            }
            return Area::FindBar;
        }
        if let Some(s) = g.status
            && s.contains(x, y)
        {
            for (r, k) in &g.status_hits {
                if r.contains(x, y) {
                    return Area::Status(*k);
                }
            }
            return Area::StatusBar;
        }
        if let Some(c) = &self.compare {
            for (r, b) in &c.hits {
                if r.contains(x, y) {
                    return Area::CompareButton(*b);
                }
            }
            if g.content.contains(x, y) {
                if x >= g.content.r - super::SCROLL_W {
                    return Area::CompareScroll;
                }
                return Area::Compare;
            }
            return Area::None;
        }
        if let Some(d) = g.divider
            && RectF::new(d.l - 1.0, d.t, d.r + 1.0, d.b).contains(x, y)
        {
            return Area::Divider;
        }
        if let Some(p) = g.preview
            && p.contains(x, y)
        {
            if let Some(i) = self.preview_link_at(x - p.l, y - p.t) {
                return Area::PreviewLink(i);
            }
            return Area::Preview;
        }
        if g.vscroll.contains(x, y) {
            return Area::VScroll;
        }
        if let Some(h) = g.hscroll
            && h.contains(x, y)
        {
            return Area::HScroll;
        }
        if g.gutter.contains(x, y) {
            return Area::Gutter;
        }
        if g.text.contains(x, y) {
            return Area::Text;
        }
        Area::None
    }

    pub fn cursor_for(&self, x: f32, y: f32) -> windows::core::PCWSTR {
        if self.mouse.dragging_divider {
            return IDC_SIZEWE;
        }
        if self.mouse.selecting {
            return IDC_IBEAM;
        }
        match self.area_at(x, y) {
            Area::Text | Area::Find(FindButton::FindField | FindButton::ReplaceField | FindButton::GotoField) | Area::Keys(super::keys::KeysHit::Filter) => IDC_IBEAM,
            Area::Divider => IDC_SIZEWE,
            Area::PreviewLink(_) | Area::Status(_) => IDC_HAND,
            Area::Gutter => IDC_ARROW,
            _ => IDC_ARROW,
        }
    }

    /// Char position under a point in the text area.
    pub fn pos_at_point(&mut self, x: f32, y: f32) -> usize {
        let g = self.geom.text;
        let m = self.fonts.m;
        let sx = if self.wrap_on() { 0.0 } else { self.doc().view.scroll_x };
        let wrap_cols = long_cols(self.wrap_width(), &m);
        let rope = self.doc().editor.rope.clone();
        if self.view.placed.is_empty() {
            return 0;
        }
        let ly = y - g.t;
        // Below the last line on screen: end of document if it is visible.
        if ly > self.view.bottom(&m) {
            let last = self.view.placed.last().unwrap();
            if last.line + 1 >= rope.len_lines() {
                let lx = x - g.l - TEXT_PAD + sx;
                let p = self.view.pos_at(&rope, lx, last.y + last.entry.height(&m) - 1.0, &m, wrap_cols);
                return p;
            }
        }
        self.view.pos_at(&rope, x - g.l - TEXT_PAD + sx, ly, &m, wrap_cols)
    }

    // ------------------------------------------------------------------ mouse

    pub fn on_mouse_down(&mut self, b: Button, x: f32, y: f32, ctrl: bool, shift: bool, alt: bool) {
        self.clear_hover_tip();
        // Click count (double / triple click).
        let count = match self.mouse.last_click {
            Some((t, lx, ly, n)) if b == Button::Left && t.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128 && (lx - x).abs() < 4.0 && (ly - y).abs() < 4.0 => {
                n % 3 + 1
            }
            _ => 1,
        };
        if b == Button::Left {
            self.mouse.last_click = Some((Instant::now(), x, y, count));
        }
        let area = self.area_at(x, y);
        // The shortcuts editor: clicks inside go to it, clicks elsewhere close it.
        if self.keys.is_some() {
            if let Area::Keys(h) = area {
                self.keys_mouse_down(h, b == Button::Left && count == 2);
                return;
            }
            self.close_shortcuts();
        }
        // Clicking outside a bar field returns focus to the editor (clicks in the focused
        // preview keep it there).
        let in_preview = self.focus == Focus::Preview && matches!(area, Area::Preview | Area::PreviewLink(_));
        if !matches!(area, Area::Find(_) | Area::FindBar) && self.focus != Focus::Editor && !in_preview && b == Button::Left {
            if self.find.goto.is_some() {
                self.find.goto = None;
            }
            self.focus = Focus::Editor;
            self.invalidate();
        }
        match (b, area) {
            (Button::Left, Area::Tab(i)) => {
                self.activate(i);
                self.mouse.drag_tab = Some((i, x, false));
                self.capture();
            }
            (Button::Middle, Area::Tab(i) | Area::TabClose(i)) => {
                self.close_tab(i);
            }
            (Button::Left, Area::TabClose(i)) => {
                self.close_tab(i);
            }
            (Button::Left, Area::NewTab) => {
                self.new_tab();
            }
            (Button::Left, Area::PreviewButton) => {
                self.toggle_preview();
            }
            (Button::Left, Area::TabStrip) if count == 2 => {
                self.new_tab();
            }
            (Button::Right, Area::Tab(i)) => self.tab_context_menu(i),
            (Button::Left, Area::Find(fb)) => {
                self.find_button(fb);
                if matches!(fb, FindButton::FindField | FindButton::ReplaceField | FindButton::GotoField) {
                    self.click_field(fb, x, count);
                }
            }
            (Button::Left, Area::Status(k)) => self.status_click(k),
            (Button::Left, Area::CompareButton(cb)) => self.compare_button(cb),
            (Button::Left, Area::CompareScroll) => {
                self.mouse.dragging_compare_scroll = true;
                self.capture();
                self.compare_scroll_to_y(y);
            }
            (Button::Left, Area::Divider) => {
                self.mouse.dragging_divider = true;
                self.capture();
                self.invalidate();
            }
            (Button::Left, Area::PreviewLink(i)) => self.open_preview_link(i),
            (Button::Left, Area::VScroll) => {
                let track = self.geom.vscroll;
                let total = self.max_scroll();
                let visible = self.visible_lines() as f64;
                let thumb = Self::vthumb(track, self.doc().view.scroll_line, total, visible);
                if thumb.contains(x, y) {
                    self.mouse.dragging_vscroll = Some(y - thumb.t);
                    self.capture();
                } else {
                    let page = (self.visible_lines() as f64 - 1.0).max(1.0);
                    let s = self.doc().view.scroll_line;
                    self.set_scroll(if y < thumb.t { s - page } else { s + page });
                }
            }
            (Button::Left, Area::HScroll) => {
                let track = self.geom.hscroll.unwrap();
                let content = self.view.max_width + TEXT_PAD * 2.0 + self.fonts.m.char_w * 4.0;
                let thumb = Self::hthumb(track, self.doc().view.scroll_x, content, self.geom.text.w());
                if thumb.contains(x, y) {
                    self.mouse.dragging_hscroll = Some(x - thumb.l);
                    self.capture();
                } else {
                    let sx = self.doc().view.scroll_x;
                    let page = self.geom.text.w() * 0.8;
                    self.set_scroll_x(if x < thumb.l { sx - page } else { sx + page });
                }
            }
            (Button::Left, Area::Gutter) => {
                let p = self.pos_at_point(self.geom.text.l + 1.0, y);
                let e = &self.doc().editor;
                let line = e.line_of(p);
                let (a, b) = (e.line_start(line), e.line_full_end(line));
                if shift {
                    let anchor = e.primary().anchor;
                    let sel = if b > anchor { Selection::new(anchor.min(a), b) } else { Selection::new(anchor, a) };
                    self.doc_mut().editor.set_selections(vec![sel]);
                } else {
                    self.doc_mut().editor.set_selections(vec![Selection::new(a, b)]);
                }
                self.mouse.selecting = true;
                self.mouse.select_mode = SelectMode::Line;
                self.mouse.select_origin = (a, b);
                self.mouse.drag_sel = 0;
                self.capture();
                self.doc_mut().editor.seal_undo();
                self.after_move();
            }
            (Button::Left, Area::Text) => {
                let p = self.pos_at_point(x, y);
                let e = &self.docs.as_slice()[self.docs.active()].editor;
                let (a, b) = match count {
                    2 => movement::word_at(&e.rope, p),
                    3 => {
                        let l = e.line_of(p);
                        (e.line_start(l), e.line_full_end(l))
                    }
                    _ => (p, p),
                };
                self.mouse.select_mode = match count {
                    2 => SelectMode::Word,
                    3 => SelectMode::Line,
                    _ => SelectMode::Char,
                };
                self.mouse.select_origin = (a, b);
                let mut sels = e.selections().to_vec();
                if alt && count == 1 && !self.wrap_on() {
                    // Column selection.
                    let line = e.line_of(p);
                    self.mouse.select_mode = SelectMode::Column;
                    self.mouse.column_anchor = (line, self.column_at_x(x));
                    self.doc_mut().editor.set_selections(vec![Selection::caret(p)]);
                    self.mouse.drag_sel = 0;
                } else if ctrl {
                    // Add a caret (or remove one already there).
                    if count == 1
                        && sels.len() > 1
                        && let Some(k) = sels.iter().position(|s| s.is_empty() && s.head == p)
                    {
                        sels.remove(k);
                        self.doc_mut().editor.set_selections(sels);
                        self.after_move();
                        return;
                    }
                    sels.push(Selection::new(a, b));
                    let n = sels.len() - 1;
                    self.doc_mut().editor.set_selections_with_primary(sels, n);
                    self.mouse.drag_sel = self.doc().editor.primary_index();
                } else if shift && count == 1 {
                    let anchor = e.primary().anchor;
                    self.doc_mut().editor.set_selections(vec![Selection::new(anchor, p)]);
                    self.mouse.drag_sel = 0;
                } else {
                    self.doc_mut().editor.set_selections(vec![Selection::new(a, b)]);
                    self.mouse.drag_sel = 0;
                }
                self.mouse.selecting = true;
                self.capture();
                self.doc_mut().editor.seal_undo();
                self.goal_cols = None;
                self.after_move();
            }
            (Button::Right, Area::Text) => {
                // Move the caret unless clicking inside a selection.
                let p = self.pos_at_point(x, y);
                let inside = self.doc().editor.selections().iter().any(|s| s.start() <= p && p <= s.end() && !s.is_empty());
                if !inside {
                    self.doc_mut().editor.set_caret(p);
                    self.after_move();
                }
                self.text_context_menu();
            }
            _ => {}
        }
    }

    fn capture(&mut self) {
        unsafe {
            SetCapture(self.hwnd);
        }
    }

    fn click_field(&mut self, fb: FindButton, x: f32, count: u32) {
        let rect = self.find.hits.iter().find(|(_, b)| *b == fb).map(|(r, _)| *r);
        let Some(r) = rect else { return };
        let ui = self.fonts.ui.clone();
        let field = match fb {
            FindButton::FindField => &mut self.find.find,
            FindButton::ReplaceField => &mut self.find.repl,
            _ => match &mut self.find.goto {
                Some(t) => t,
                None => return,
            },
        };
        if count >= 2 {
            field.select_all();
            return;
        }
        let text = field.text();
        let Ok(l) = self.dw.layout_str(&text, &ui, 100_000.0, 100.0) else { return };
        let (u, _) = crate::ui::gfx::hit_point(&l, x - r.l - 7.0 + field.scroll_x, 2.0);
        let mut acc = 0u32;
        let mut ch = 0;
        for c in text.chars() {
            if acc >= u {
                break;
            }
            acc += c.len_utf16() as u32;
            ch += 1;
        }
        field.ed.set_caret(ch);
        self.invalidate();
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.mouse.pos = (x, y);
        if let Some((i, sx, moved)) = self.mouse.drag_tab {
            if moved || (x - sx).abs() > 6.0 {
                self.mouse.drag_tab = Some((i, sx, true));
                let to = logic::drop_index(&self.geom.tabs, i, x);
                if to != i {
                    self.docs.move_tab(i, to);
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
            let content = self.view.max_width + TEXT_PAD * 2.0 + self.fonts.m.char_w * 4.0;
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
    fn column_at_x(&self, x: f32) -> usize {
        let m = self.fonts.m;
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

    fn extend_drag(&mut self, x: f32, y: f32) {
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
        let m = self.fonts.m;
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

    pub fn on_mouse_up(&mut self, b: Button, x: f32, y: f32) {
        let _ = (x, y);
        if b != Button::Left {
            return;
        }
        let had = self.mouse.selecting
            || self.mouse.dragging_divider
            || self.mouse.dragging_vscroll.is_some()
            || self.mouse.dragging_hscroll.is_some()
            || self.mouse.drag_tab.is_some()
            || self.mouse.dragging_compare_scroll;
        if self.mouse.dragging_divider {
            // Persist the split once, when the drag ends.
            self.save_setting("markdown_preview_width", serde_json::json!((self.settings.markdown_preview_width * 1000.0).round() / 1000.0));
        }
        self.mouse.selecting = false;
        self.mouse.dragging_divider = false;
        self.mouse.dragging_vscroll = None;
        self.mouse.dragging_hscroll = None;
        self.mouse.dragging_compare_scroll = false;
        self.mouse.drag_tab = None;
        if had {
            unsafe {
                let _ = ReleaseCapture();
                let _ = KillTimer(Some(self.hwnd), TIMER_AUTOSCROLL);
            }
            self.invalidate();
        }
    }

    pub fn on_wheel(&mut self, delta: i32, horizontal: bool, ctrl: bool, shift: bool, x: f32, y: f32) {
        self.clear_hover_tip();
        if ctrl {
            self.exec(if delta > 0 { Command::ZoomIn } else { Command::ZoomOut });
            return;
        }
        let mut lines_per = 3u32;
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, Some(&mut lines_per as *mut u32 as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        }
        let lines_per = if lines_per == u32::MAX { self.visible_lines() as u32 } else { lines_per.max(1) };
        let steps = delta as f64 / 120.0;
        let area = self.area_at(x, y);
        if let Area::Keys(_) = area {
            if !horizontal {
                self.keys_wheel(steps);
            }
            return;
        }
        if self.compare.is_some() {
            if horizontal || shift {
                if let Some(c) = &mut self.compare {
                    c.scroll_x = (c.scroll_x + steps as f32 * 40.0).max(0.0);
                }
                self.invalidate();
            } else {
                self.compare_scroll_by(-steps * lines_per as f64);
            }
            return;
        }
        if matches!(area, Area::Preview | Area::PreviewLink(_)) {
            self.preview.scroll = (self.preview.scroll - steps as f32 * lines_per as f32 * 20.0).max(0.0);
            self.invalidate();
            return;
        }
        if horizontal || shift {
            if !self.wrap_on() {
                let sx = self.doc().view.scroll_x;
                let sign = if horizontal { 1.0 } else { -1.0 };
                self.set_scroll_x(sx + sign * steps as f32 * self.fonts.m.char_w * 8.0);
            }
            return;
        }
        self.scroll_by_lines(-steps * lines_per as f64);
        if self.mouse.selecting {
            let (mx, my) = self.mouse.pos;
            self.render();
            self.extend_drag(mx, my);
        }
    }

    fn compare_scroll_to_y(&mut self, y: f32) {
        let t = self.geom.content.t + 30.0;
        let h = (self.geom.content.b - t).max(1.0);
        if let Some(c) = &mut self.compare {
            let f = ((y - t) / h).clamp(0.0, 1.0) as f64;
            c.scroll = (f * c.rows.len().saturating_sub(1) as f64).round();
        }
        self.invalidate();
    }

    // ------------------------------------------------------------------ menus

    fn tab_context_menu(&mut self, i: usize) {
        self.activate(i);
        let has_path = self.doc().path.is_some();
        let mut items: Vec<Option<Command>> =
            vec![Some(Command::CloseTab), Some(Command::CloseOthers), Some(Command::CloseAll), None, Some(Command::ReopenClosed), None, Some(Command::Save), Some(Command::SaveAs)];
        if has_path {
            items.extend([None, Some(Command::CopyPath), Some(Command::OpenFolder), Some(Command::Reload)]);
        }
        items.extend([None, Some(Command::Compare)]);
        self.popup_commands(&items);
    }

    fn text_context_menu(&mut self) {
        let mut items = vec![
            Some(Command::Undo),
            Some(Command::Redo),
            None,
            Some(Command::Cut),
            Some(Command::Copy),
            Some(Command::Paste),
            None,
            Some(Command::SelectAll),
            None,
            Some(Command::UpperCase),
            Some(Command::LowerCase),
            None,
            Some(Command::FormatDocument),
        ];
        if self.preview_visible() || self.current_lang() == crate::syntax::Lang::Markdown {
            items.push(Some(Command::MarkdownPreview));
        }
        self.popup_commands(&items);
    }

    /// Whether a find, replace or go-to field has keyboard focus.
    pub fn bar_focused(&self) -> bool {
        matches!(self.focus, Focus::Find | Focus::Replace | Focus::Goto | Focus::FindButton(_)) && self.find.bar_height() > 0.0
    }

    /// F6 (Shift+F6 backwards): moves focus between the editor, the open find or go-to bar and
    /// the Markdown preview.
    pub fn cycle_region(&mut self, back: bool) -> bool {
        let regions = self.f6_regions();
        if regions.len() < 2 {
            return false;
        }
        let i = self.region_of(self.focus);
        let n = regions.len();
        self.focus = regions[if back { (i + n - 1) % n } else { (i + 1) % n }];
        // The preview starts with the pane itself; Tab goes to its first link.
        if self.focus == Focus::Preview {
            self.preview.focus_link = None;
        }
        self.invalidate();
        true
    }

    /// Shift+F10 or the Menu key: the editor's context menu, at the caret.
    pub fn keyboard_context_menu(&mut self) {
        if self.focus != Focus::Editor || self.keys.is_some() || self.compare.is_some() {
            return;
        }
        let r = self.caret_rects.first().copied().filter(|r| self.geom.text.contains(r.l, r.t)).unwrap_or(RectF::xywh(self.geom.text.l, self.geom.text.t, 0.0, 0.0));
        let mut pt = windows::Win32::Foundation::POINT { x: (r.l * self.scale) as i32, y: (r.b * self.scale) as i32 };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
        }
        self.popup_at = Some((pt.x, pt.y));
        self.text_context_menu();
    }

    fn popup_commands(&mut self, items: &[Option<Command>]) {
        let menu = crate::ui::menu::build_popup(items, &self.keymap);
        crate::ui::menu::update_states(menu, &|id| self.menu_checked(id), &|id| self.menu_enabled(id));
        let mut pt = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        if let Some((x, y)) = self.popup_at.take() {
            pt = windows::Win32::Foundation::POINT { x, y };
        }
        let id = platform::track_popup(self.hwnd, menu, pt.x, pt.y);
        unsafe {
            let _ = DestroyMenu(menu);
        }
        if id != 0 {
            self.on_menu_command(id as u16);
        }
    }

    pub fn on_menu_command(&mut self, id: u16) {
        match crate::ui::menu::action_for_id(id) {
            Some(crate::ui::menu::MenuAction::Command(c)) => self.exec(c),
            Some(crate::ui::menu::MenuAction::Language(l)) => self.set_language(l),
            None => {}
        }
    }

    pub(super) fn status_click(&mut self, k: StatusKind) {
        let items: Vec<Option<Command>> = match k {
            StatusKind::Encoding => vec![
                Some(Command::EncUtf8),
                Some(Command::EncUtf8Bom),
                Some(Command::EncUtf16Le),
                Some(Command::EncUtf16Be),
                Some(Command::EncAnsi),
                None,
                Some(Command::ReopenUtf8),
                Some(Command::ReopenUtf16Le),
                Some(Command::ReopenUtf16Be),
                Some(Command::ReopenAnsi),
            ],
            StatusKind::LineEnding => vec![Some(Command::EolCrlf), Some(Command::EolLf), Some(Command::EolCr)],
            StatusKind::Indent => vec![
                Some(Command::IndentSpaces),
                Some(Command::IndentTabs),
                None,
                Some(Command::IndentSize2),
                Some(Command::IndentSize3),
                Some(Command::IndentSize4),
                Some(Command::IndentSize8),
                None,
                Some(Command::IndentDetect),
                Some(Command::IndentDefault),
                None,
                Some(Command::FormatDocument),
                Some(Command::Reindent),
                Some(Command::TabsToSpaces),
                Some(Command::SpacesToTabs),
            ],
            StatusKind::Wrap => {
                self.exec(Command::WordWrap);
                return;
            }
            StatusKind::Position => {
                self.exec(Command::GoToLine);
                return;
            }
            StatusKind::Language => {
                let menu = crate::ui::menu::build_language_popup(&self.keymap);
                crate::ui::menu::update_states(menu, &|id| self.menu_checked(id), &|id| self.menu_enabled(id));
                let mut pt = windows::Win32::Foundation::POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                let id = platform::track_popup(self.hwnd, menu, pt.x, pt.y);
                unsafe {
                    let _ = DestroyMenu(menu);
                }
                if id != 0 {
                    self.on_menu_command(id as u16);
                }
                return;
            }
            _ => return,
        };
        self.popup_commands(&items);
    }

    /// Writes one key of settings.json, keeping the rest of the file (and comments) intact
    /// where possible.
    pub fn save_setting(&mut self, key: &str, value: serde_json::Value) {
        let path = self.settings_path.clone();
        let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "{\n}\n".to_string());
        let new = crate::config::set_key(&text, key, &value);
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Err(e) = crate::storage::atomic_write(&path, new.as_bytes()) {
            self.set_status(format!("Cannot save settings: {e}"));
        }
    }

    // ------------------------------------------------------------------ keyboard

    /// WM_KEYDOWN / WM_SYSKEYDOWN. Returns true when handled.
    pub fn on_key_down(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        if matches!(VIRTUAL_KEY(vk), VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN) {
            return false;
        }
        self.clear_hover_tip();
        self.reset_blink();
        if self.keys.is_some() {
            return self.keys_key(vk, ctrl, shift, alt);
        }
        // F6 / Shift+F6 move between the editor and the find bar.
        if VIRTUAL_KEY(vk) == VK_F6 && !ctrl && !alt {
            return self.cycle_region(shift);
        }
        // Context menu from the keyboard.
        if (VIRTUAL_KEY(vk) == VK_F10 && shift && !ctrl && !alt) || VIRTUAL_KEY(vk) == VK_APPS {
            self.keyboard_context_menu();
            return true;
        }
        if let Some(r) = self.chrome_key(vk, ctrl, shift, alt) {
            return r;
        }
        if self.focus == Focus::Preview {
            if self.preview_key(vk, ctrl, shift, alt) {
                return true;
            }
            // Commands still work; editing keys do not reach the hidden caret.
            if let Some(c) = self.keymap.lookup(KeyChord::new(ctrl, shift, alt, vk)) {
                self.exec(c);
                return true;
            }
            return false;
        }
        if self.bar_focused() {
            // Commands that make sense from the bar.
            let chord = KeyChord::new(ctrl, shift, alt, vk);
            if let Some(c) = self.keymap.lookup(chord)
                && matches!(
                    c,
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
            {
                self.exec(c);
                return true;
            }
            if self.bar_key(vk, ctrl, shift, alt) {
                return true;
            }
        }
        let chord = KeyChord::new(ctrl, shift, alt, vk);
        if let Some(c) = self.keymap.lookup(chord) {
            self.exec(c);
            return true;
        }
        // Editing keys never reach the hidden editor caret from a bar button.
        if alt || matches!(self.focus, Focus::FindButton(_)) {
            return false;
        }
        if self.compare.is_some() {
            let page = self.compare_visible_rows() as f64 - 1.0;
            match VIRTUAL_KEY(vk) {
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
            return true;
        }
        let k = VIRTUAL_KEY(vk);
        let eol = self.doc().line_ending.as_str();
        match k {
            VK_ESCAPE => {
                if self.find.bar_height() > 0.0 {
                    self.close_find();
                } else if self.doc().editor.selections().len() > 1 || self.doc().editor.has_selection() {
                    let p = self.doc().editor.primary();
                    self.doc_mut().editor.set_selections(vec![Selection::caret(p.head)]);
                    self.after_move();
                } else {
                    return false;
                }
            }
            VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                let motion = match (k, ctrl) {
                    (VK_LEFT, false) => Motion::Left,
                    (VK_LEFT, true) => Motion::WordLeft,
                    (VK_RIGHT, false) => Motion::Right,
                    (VK_RIGHT, true) => Motion::WordRight,
                    (VK_HOME, false) => Motion::Home,
                    (VK_HOME, true) => Motion::DocStart,
                    (VK_END, false) => Motion::End,
                    _ => Motion::DocEnd,
                };
                self.goal_cols = None;
                self.doc_mut().editor.move_carets(motion, shift);
                self.doc_mut().editor.seal_undo();
                self.after_move();
            }
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                if ctrl && (k == VK_UP || k == VK_DOWN) {
                    self.scroll_by_lines(if k == VK_UP { -1.0 } else { 1.0 });
                    return true;
                }
                let page = self.visible_lines().saturating_sub(1).max(1) as isize;
                let delta = match k {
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
                if matches!(k, VK_PRIOR | VK_NEXT) {
                    let s = self.doc().view.scroll_line;
                    self.set_scroll(s + delta as f64);
                }
                self.after_move();
                self.goal_cols = Some(goals);
            }
            VK_BACK => {
                self.edit_op(|e| if ctrl { e.delete_word(false) } else { e.backspace() });
            }
            VK_DELETE => {
                if shift && !ctrl {
                    self.copy(true);
                } else {
                    self.edit_op(|e| if ctrl { e.delete_word(true) } else { e.delete_forward() });
                }
            }
            VK_RETURN => {
                if ctrl {
                    return false;
                }
                self.edit_op(|e| e.newline(eol));
            }
            VK_TAB => {
                if ctrl {
                    return false;
                }
                let multi_line = self.doc().editor.selections().iter().any(|s| !s.is_empty() && self.doc().editor.line_of(s.start()) != self.doc().editor.line_of(s.end()));
                if shift {
                    self.edit_op(|e| e.unindent_lines());
                } else if multi_line {
                    self.edit_op(|e| e.indent_lines());
                } else {
                    self.edit_op(|e| e.tab());
                }
            }
            VK_INSERT if shift && !ctrl => self.paste(),
            VK_INSERT if ctrl && !shift => self.copy(false),
            _ => return false,
        }
        true
    }

    /// WM_CHAR (UTF-16 unit).
    pub fn on_char(&mut self, unit: u16) {
        let c = if (0xD800..0xDC00).contains(&unit) {
            self.mouse.high_surrogate = Some(unit);
            return;
        } else if (0xDC00..0xE000).contains(&unit) {
            match self.mouse.high_surrogate.take() {
                Some(hi) => char::decode_utf16([hi, unit]).next().and_then(|r| r.ok()),
                None => None,
            }
        } else {
            char::from_u32(unit as u32)
        };
        let Some(c) = c else { return };
        if c < ' ' || c == '\u{7F}' {
            return;
        }
        if self.keys.is_some() {
            self.keys_char(c);
            return;
        }
        if matches!(self.focus, Focus::Preview | Focus::TabStrip(_) | Focus::Status(_) | Focus::CompareRight | Focus::CompareButton(_)) {
            return;
        }
        if self.bar_focused() {
            self.bar_char(c);
            return;
        }
        if self.compare.is_some() {
            return;
        }
        self.goal_cols = None;
        let s = c.to_string();
        let v = self.doc().editor.version;
        self.doc_mut().editor.replace_selections(EditKind::Typing, |_, _| s.clone());
        if c == ' ' {
            self.doc_mut().editor.seal_undo();
        }
        if self.doc().editor.version != v {
            self.after_edit();
        }
    }

    /// Positions the IME composition window at the caret.
    pub fn ime_position(&mut self) {
        use windows::Win32::UI::Input::Ime::*;
        let Some(r) = self.caret_rects.first() else { return };
        // Called on every paint (including caret blinks): tell the IME only when the caret
        // moved, as each call is a round trip to the text services.
        let pos = ((r.l * self.scale) as i32, (r.t * self.scale) as i32);
        if self.mouse.ime_pos == Some(pos) {
            return;
        }
        self.mouse.ime_pos = Some(pos);
        unsafe {
            let himc = ImmGetContext(self.hwnd);
            if himc.is_invalid() {
                return;
            }
            let cf = COMPOSITIONFORM {
                dwStyle: CFS_POINT,
                ptCurrentPos: windows::Win32::Foundation::POINT { x: (r.l * self.scale) as i32, y: (r.t * self.scale) as i32 },
                ..Default::default()
            };
            let _ = ImmSetCompositionWindow(himc, &cf);
            let _ = ImmReleaseContext(self.hwnd, himc);
        }
    }
}
