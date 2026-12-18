//! The find bar, its focus rings, and the status bar.

use super::outline;
use crate::app::find::FindButton;
use crate::app::logic::{self, StatusInfo, StatusKind};
use crate::app::textinput::TextInput;
use crate::app::{App, Focus};
use crate::ui::gfx::{self, RectF};

impl App {
    pub(super) fn paint_find_bar(&mut self) {
        let Some(bar) = self.geom.find_bar else { return };
        self.surface.fill(bar, self.look.pal.chrome_bg);
        self.surface.fill(RectF::new(bar.l, bar.b - 1.0, bar.r, bar.b), self.look.pal.border);
        let ui = self.look.fonts.ui.clone();
        // Sizes follow the Windows "Text size" setting.
        let u = self.ui_scale();
        let mut hits: Vec<(RectF, FindButton)> = Vec::new();
        let row_h = 26.0 * u;
        let y0 = bar.t + 4.0 * u;
        let ty = y0 + (row_h - self.look.fonts.ui_m.line_h) / 2.0;
        if self.find.goto.is_some() {
            let w = self.text_at("Go to line:", &ui, 10.0 * u, ty, 200.0 * u, self.look.pal.fg);
            let fr = RectF::xywh(20.0 * u + w, y0, 160.0 * u, row_h);
            let t = self.find.goto.take().unwrap();
            self.paint_field(fr, &t, self.focus == Focus::Goto, 13);
            self.find.goto = Some(t);
            hits.push((fr, FindButton::GotoField));
            self.text_at("line or line:column, Enter to go, Esc to close", &ui, fr.r + 12.0 * u, ty, bar.w() - fr.r - 60.0 * u, self.look.pal.muted);
            let cb = RectF::xywh(bar.r - 34.0 * u, y0, 26.0 * u, row_h);
            let hover = self.find.hover == Some(FindButton::Close);
            self.paint_button(cb, "", false, hover);
            self.draw_x(cb, self.look.pal.fg, if hover { self.look.pal.button_hover } else { self.look.pal.button_bg });
            hits.push((cb, FindButton::Close));
            self.paint_bar_focus(&hits);
            self.find.hits = hits;
            return;
        }
        // Toggle replace.
        let tb = RectF::xywh(6.0 * u, y0, 22.0 * u, row_h);
        self.paint_button(tb, if self.find.replace { "\u{25BE}" } else { "\u{25B8}" }, false, self.find.hover == Some(FindButton::ToggleReplace));
        hits.push((tb, FindButton::ToggleReplace));
        let field_w = (bar.w() * 0.35).clamp(160.0 * u, 420.0 * u);
        let fr = RectF::xywh(34.0 * u, y0, field_w, row_h);
        let t = std::mem::take(&mut self.find.find);
        self.paint_field(fr, &t, self.focus == Focus::Find, 11);
        self.find.find = t;
        hits.push((fr, FindButton::FindField));
        let mut x = fr.r + 8.0 * u;
        let counter = self.match_counter();
        let cc = if self.find.error.is_some() { self.look.pal.error } else { self.look.pal.muted };
        let cw = self.text_at(&counter, &ui, x, ty, 180.0 * u, cc);
        x += cw.max(70.0 * u) + 8.0 * u;
        for (label, b, on) in [
            ("Aa", FindButton::Case, self.find.case),
            ("W", FindButton::Word, self.find.word),
            (".*", FindButton::Regex, self.find.regex),
            ("All tabs", FindButton::AllTabs, self.find.all_tabs),
        ] {
            let w = self.text_width(label, &ui) + 14.0 * u;
            let r = RectF::xywh(x, y0, w.max(28.0 * u), row_h);
            self.paint_button(r, label, on, self.find.hover == Some(b));
            hits.push((r, b));
            x = r.r + 4.0 * u;
        }
        x += 6.0 * u;
        for (label, b) in [("\u{2191}", FindButton::Prev), ("\u{2193}", FindButton::Next)] {
            let r = RectF::xywh(x, y0, 28.0 * u, row_h);
            self.paint_button(r, label, false, self.find.hover == Some(b));
            hits.push((r, b));
            x = r.r + 4.0 * u;
        }
        let cb = RectF::xywh(bar.r - 34.0 * u, y0, 26.0 * u, row_h);
        let hover = self.find.hover == Some(FindButton::Close);
        self.paint_button(cb, "", false, hover);
        self.draw_x(cb, self.look.pal.fg, if hover { self.look.pal.button_hover } else { self.look.pal.button_bg });
        hits.push((cb, FindButton::Close));
        if self.find.replace {
            let y1 = y0 + row_h + 6.0 * u;
            let rr = RectF::xywh(34.0 * u, y1, field_w, row_h);
            let t = std::mem::take(&mut self.find.repl);
            self.paint_field(rr, &t, self.focus == Focus::Replace, 12);
            self.find.repl = t;
            hits.push((rr, FindButton::ReplaceField));
            let mut x = rr.r + 8.0 * u;
            for (label, b) in [("Replace", FindButton::ReplaceOne), ("Replace All", FindButton::ReplaceAll)] {
                let w = self.text_width(label, &ui) + 16.0 * u;
                let r = RectF::xywh(x, y1, w, row_h);
                self.paint_button(r, label, false, self.find.hover == Some(b));
                hits.push((r, b));
                x = r.r + 4.0 * u;
            }
        }
        self.paint_bar_focus(&hits);
        self.find.hits = hits;
    }

    /// The focus ring of the bar button that has keyboard focus.
    fn paint_bar_focus(&mut self, hits: &[(RectF, FindButton)]) {
        let Focus::FindButton(b) = self.focus else { return };
        if !self.focused {
            return;
        }
        if let Some(&(r, _)) = hits.iter().find(|(_, h)| *h == b) {
            outline(&mut self.surface, r, 2.0, self.look.pal.accent);
        }
    }

    pub(in crate::app) fn paint_button(&mut self, r: RectF, label: &str, on: bool, hover: bool) {
        let bg = if on {
            self.look.pal.button_on
        } else if hover {
            self.look.pal.button_hover
        } else {
            self.look.pal.button_bg
        };
        self.surface.fill(r, bg);
        if on {
            // Pressed is also shown by a bar, not by colour alone.
            self.surface.fill(RectF::new(r.l + 3.0, r.b - 3.0, r.r - 3.0, r.b - 1.0), self.look.pal.fg);
        }
        if !label.is_empty() {
            let ui = self.look.fonts.ui.clone();
            let w = self.text_width(label, &ui);
            self.text_at(label, &ui, r.l + (r.w() - w) / 2.0, r.t + (r.h() - self.look.fonts.ui_m.line_h) / 2.0, r.w(), self.look.pal.fg);
        }
    }

    /// Paints a single-line input field (text, selection, caret).
    /// Draws a one-line field; `id` is its accessibility node (positions are recorded for it).
    pub(in crate::app) fn paint_field(&mut self, r: RectF, t: &TextInput, focused: bool, id: u32) {
        self.surface.fill(r, if focused { self.look.pal.accent } else { self.look.pal.input_border });
        // The focused field has a 2 DIP border in the accent colour.
        let bw = if focused { 2.0 } else { 1.0 };
        let inner = RectF::new(r.l + bw, r.t + bw, r.r - bw, r.b - bw);
        self.surface.fill(inner, self.look.pal.input_bg);
        let ui = self.look.fonts.ui.clone();
        let text = t.text();
        let Ok(l) = self.dw.layout_str(&text, &ui, 100_000.0, 100.0) else { return };
        let x0 = inner.l + 6.0 - t.scroll_x;
        let y0 = inner.t + (inner.h() - self.look.fonts.ui_m.line_h) / 2.0;
        self.surface.push_clip(inner);
        let to_u16 = |c: usize| -> u32 { text.chars().take(c).map(|ch| ch.len_utf16() as u32).sum() };
        for s in t.ed.selections() {
            if !s.is_empty() {
                let (a, b) = (to_u16(s.start()), to_u16(s.end()));
                for rr in gfx::range_rects(&l, a, b - a) {
                    self.surface.fill(RectF::new(x0 + rr.l, y0 + rr.t, x0 + rr.r, y0 + rr.b), if focused { self.look.pal.selection } else { self.look.pal.selection_inactive });
                }
                // Selected text in the selection foreground.
                gfx::set_effect(&self.dw, &l, crate::syntax::Tok::Selected as usize, a, b - a);
            }
        }
        self.surface.draw_layout(&self.dw, &l, x0, y0, self.look.pal.fg, &self.look.slots);
        // Exact character positions, for UI Automation.
        let mut xs = Vec::with_capacity(text.len() + 1);
        let mut u = 0u32;
        xs.push(x0 + gfx::hit_position(&l, 0, false).0);
        for ch in text.chars().take(2000) {
            u += ch.len_utf16() as u32;
            xs.push(x0 + gfx::hit_position(&l, u, false).0);
        }
        self.uia.fields.push((id, RectF::new(inner.l, y0, inner.r, y0 + self.look.fonts.ui_m.line_h), xs));
        if focused {
            let (cx, _, _) = gfx::hit_position(&l, to_u16(t.ed.primary().head), false);
            let caret = RectF::xywh(x0 + cx, y0, self.caret_width().max(1.5), self.look.fonts.ui_m.line_h);
            self.surface.fill(caret, self.look.pal.caret);
            self.uia.field_caret = Some(caret);
        }
        self.surface.pop_clip();
    }

    // ------------------------------------------------------------------ status bar

    pub(super) fn paint_status(&mut self, r: RectF) {
        self.surface.fill(r, self.look.pal.status_bg);
        self.surface.fill(RectF::new(r.l, r.t, r.r, r.t + 1.0), self.look.pal.border);
        let d = self.doc();
        let e = &d.editor;
        let p = e.primary();
        let line = e.line_of(p.head);
        let col = crate::editor::movement::display_col(&e.rope, p.head, e.tab_width);
        let sel_chars: usize = e.selections().iter().map(|s| s.len()).sum();
        let sel_lines = if p.is_empty() { 0 } else { e.line_of(p.end()) - e.line_of(p.start()) + 1 };
        let lang = self.current_lang();
        let enc = d.encoding.name();
        let le = d.line_ending.name();
        let msg = if self.status_msg.is_empty() && !d.loaded { "Loading...".to_string() } else { self.status_msg.clone() };
        let info = StatusInfo {
            line,
            col,
            sel_chars,
            sel_lines,
            carets: e.selections().len(),
            total_chars: e.len_chars(),
            indent: (e.insert_spaces, e.tab_width),
            encoding: enc,
            line_ending: le,
            language: lang.name(),
            wrap: d.word_wrap,
            modified: d.is_dirty(),
            message: &msg,
        };
        let items = logic::status_items(&info);
        let ui = self.look.fonts.ui.clone();
        let ty = r.t + (r.h() - self.look.fonts.ui_m.line_h) / 2.0;
        let mut hits = Vec::new();
        // Right-aligned items.
        let mut x = r.r - 10.0;
        let mut right: Vec<(StatusKind, String, f32)> = Vec::new();
        for it in items.iter().skip(1).rev() {
            if it.text.is_empty() {
                continue;
            }
            let w = self.text_width(&it.text, &ui) + 16.0;
            x -= w;
            right.push((it.kind, it.text.clone(), x));
        }
        let msg_w = (x - 20.0).max(0.0);
        self.uia.status = vec![(RectF::new(r.l, r.t, r.l + 10.0 + msg_w, r.b), StatusKind::Message, items[0].text.clone())];
        let mc = if msg.starts_with("Cannot") || msg.contains("failed") { self.look.pal.error } else { self.look.pal.status_fg };
        self.text_at(&items[0].text, &ui, r.l + 10.0, ty, msg_w, mc);
        for (kind, text, x) in right {
            let w = self.text_width(&text, &ui) + 16.0;
            let hr = RectF::new(x, r.t + 1.0, x + w, r.b);
            self.uia.status.push((hr, kind, text.clone()));
            let clickable = matches!(kind, StatusKind::Indent | StatusKind::Encoding | StatusKind::LineEnding | StatusKind::Language | StatusKind::Wrap | StatusKind::Position);
            if clickable && self.mouse.hover_status == Some(kind) {
                self.surface.fill(hr, self.look.pal.status_hover);
            }
            self.text_at(&text, &ui, x + 8.0, ty, w, self.look.pal.status_fg);
            if clickable {
                hits.push((hr, kind));
            }
        }
        self.geom.status_hits = hits;
    }
}
