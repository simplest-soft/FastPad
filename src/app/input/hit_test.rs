//! Hit testing: the area under a point, the cursor shape, the text position at a point.

use super::Area;
use crate::app::App;
use crate::app::find::FindButton;
use crate::app::logic;
use crate::app::paint::TEXT_PAD;
use crate::ui::editor_view::long_cols;
use crate::ui::gfx::RectF;
use windows::Win32::UI::WindowsAndMessaging::*;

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
            return Area::Keys(hit.unwrap_or(crate::app::keys::KeysHit::Body));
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
                if x >= g.content.r - crate::app::SCROLL_W {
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
            Area::Text | Area::Find(FindButton::FindField | FindButton::ReplaceField | FindButton::GotoField) | Area::Keys(crate::app::keys::KeysHit::Filter) => IDC_IBEAM,
            Area::Divider => IDC_SIZEWE,
            Area::PreviewLink(_) | Area::Status(_) => IDC_HAND,
            Area::Gutter => IDC_ARROW,
            _ => IDC_ARROW,
        }
    }

    /// Char position under a point in the text area.
    pub fn pos_at_point(&mut self, x: f32, y: f32) -> usize {
        let g = self.geom.text;
        let m = self.look.fonts.m;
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
}
