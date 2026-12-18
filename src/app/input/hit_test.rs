//! Hit testing: the area under a point, the cursor shape, the text position at a point.

use super::Area;
use crate::app::App;
use crate::app::find::FindButton;
use crate::app::keys::KeysHit;
use crate::app::logic;
use crate::app::paint::TEXT_PAD;
use crate::ui::editor_view::long_cols;
use crate::ui::gfx::RectF;
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    /// What is under (x, y). Small targets are tested before large areas.
    pub fn area_at(&self, x: f32, y: f32) -> Area {
        if self.geom.tab_bar.contains(x, y) {
            return self.tab_bar_area(x, y);
        }
        if let Some(area) = self.shortcuts_area(x, y).or_else(|| self.find_bar_area(x, y)).or_else(|| self.status_bar_area(x, y)) {
            return area;
        }
        if self.compare.is_some() {
            return self.compare_area(x, y);
        }
        self.preview_area(x, y).unwrap_or_else(|| self.editor_area(x, y))
    }

    fn tab_bar_area(&self, x: f32, y: f32) -> Area {
        let g = &self.geom;
        if let Some(i) = g.tab_close.iter().position(|r| !r.is_empty() && r.contains(x, y)) {
            return Area::TabClose(i);
        }
        if g.new_tab.contains(x, y) {
            return Area::NewTab;
        }
        if g.preview_button.is_some_and(|r| r.contains(x, y)) {
            return Area::PreviewButton;
        }
        let buttons_w = logic::NEW_TAB_W + if g.preview_button.is_some() { logic::PREVIEW_BUTTON_W } else { 0.0 };
        match logic::tab_at(&g.tabs, x) {
            Some(i) if x < g.tab_bar.r - buttons_w => Area::Tab(i),
            _ => Area::TabStrip,
        }
    }

    /// The shortcuts editor covers the whole content area while it is open.
    fn shortcuts_area(&self, x: f32, y: f32) -> Option<Area> {
        let panel = self.keys.as_ref().filter(|_| self.geom.content.contains(x, y))?;
        Some(Area::Keys(hit_at(&panel.hits, x, y).unwrap_or(KeysHit::Body)))
    }

    fn find_bar_area(&self, x: f32, y: f32) -> Option<Area> {
        self.geom.find_bar.filter(|r| r.contains(x, y))?;
        Some(hit_at(&self.find.hits, x, y).map_or(Area::FindBar, Area::Find))
    }

    fn status_bar_area(&self, x: f32, y: f32) -> Option<Area> {
        self.geom.status.filter(|r| r.contains(x, y))?;
        Some(hit_at(&self.geom.status_hits, x, y).map_or(Area::StatusBar, Area::Status))
    }

    /// The compare view replaces the editor and the preview.
    fn compare_area(&self, x: f32, y: f32) -> Area {
        let content = self.geom.content;
        if let Some(button) = self.compare.as_ref().and_then(|c| hit_at(&c.hits, x, y)) {
            return Area::CompareButton(button);
        }
        if !content.contains(x, y) {
            return Area::None;
        }
        if x >= content.r - crate::app::SCROLL_W { Area::CompareScroll } else { Area::Compare }
    }

    /// The divider (with a pixel of slack on each side) and the Markdown preview.
    fn preview_area(&self, x: f32, y: f32) -> Option<Area> {
        if self.geom.divider.is_some_and(|d| RectF::new(d.l - 1.0, d.t, d.r + 1.0, d.b).contains(x, y)) {
            return Some(Area::Divider);
        }
        let pane = self.geom.preview.filter(|r| r.contains(x, y))?;
        Some(self.preview_link_at(x - pane.l, y - pane.t).map_or(Area::Preview, Area::PreviewLink))
    }

    fn editor_area(&self, x: f32, y: f32) -> Area {
        let g = &self.geom;
        if g.vscroll.contains(x, y) {
            Area::VScroll
        } else if g.hscroll.is_some_and(|r| r.contains(x, y)) {
            Area::HScroll
        } else if g.gutter.contains(x, y) {
            Area::Gutter
        } else if g.text.contains(x, y) {
            Area::Text
        } else {
            Area::None
        }
    }

    pub fn cursor_for(&self, x: f32, y: f32) -> windows::core::PCWSTR {
        if self.mouse.dragging_divider {
            return IDC_SIZEWE;
        }
        if self.mouse.selecting {
            return IDC_IBEAM;
        }
        match self.area_at(x, y) {
            Area::Text | Area::Find(FindButton::FindField | FindButton::ReplaceField | FindButton::GotoField) | Area::Keys(KeysHit::Filter) => IDC_IBEAM,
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

/// The target of the first hit rectangle containing (x, y).
fn hit_at<T: Copy>(hits: &[(RectF, T)], x: f32, y: f32) -> Option<T> {
    hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, target)| *target)
}
