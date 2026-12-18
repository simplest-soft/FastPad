//! The find bar (and the go-to-line bar), its focus rings, buttons and one-line fields.

use super::outline;
use crate::app::find::{FindButton, FindState};
use crate::app::textinput::TextInput;
use crate::app::{App, Focus};
use crate::ui::gfx::{self, RectF};
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;

type BarHits = Vec<(RectF, FindButton)>;

/// The rows of the bar. Sizes follow the Windows "Text size" setting (`u`).
struct BarRows {
    bar: RectF,
    u: f32,
    row_h: f32,
    /// Top of the first row, and of a line of text centred in it.
    y0: f32,
    ty: f32,
}

impl App {
    pub(super) fn paint_find_bar(&mut self) {
        let Some(bar) = self.geom.find_bar else { return };
        self.surface.fill(bar, self.look.pal.chrome_bg);
        self.surface.fill(RectF::new(bar.l, bar.b - 1.0, bar.r, bar.b), self.look.pal.border);
        let u = self.ui_scale();
        let (row_h, y0) = (26.0 * u, bar.t + 4.0 * u);
        let rows = BarRows { bar, u, row_h, y0, ty: y0 + (row_h - self.look.fonts.ui_m.line_h) / 2.0 };
        let hits = if self.find.goto.is_some() { self.paint_goto_bar(&rows) } else { self.paint_search_bar(&rows) };
        self.paint_bar_focus(&hits);
        self.find.hits = hits;
    }

    /// "Go to line:", the field, a hint and the close button.
    fn paint_goto_bar(&mut self, rows: &BarRows) -> BarHits {
        let (ui, u) = (self.look.fonts.ui.clone(), rows.u);
        let label_w = self.text_at("Go to line:", &ui, 10.0 * u, rows.ty, 200.0 * u, self.look.pal.fg);
        let field = RectF::xywh(20.0 * u + label_w, rows.y0, 160.0 * u, rows.row_h);
        self.paint_bar_field(field, FindButton::GotoField);
        self.text_at("line or line:column, Enter to go, Esc to close", &ui, field.r + 12.0 * u, rows.ty, rows.bar.w() - field.r - 60.0 * u, self.look.pal.muted);
        vec![(field, FindButton::GotoField), self.paint_bar_close(rows)]
    }

    /// The replace toggle, the find field, match counter, options, previous/next, close, and
    /// the replace row when it is shown.
    fn paint_search_bar(&mut self, rows: &BarRows) -> BarHits {
        let u = rows.u;
        let mut hits = Vec::new();
        let toggle = RectF::xywh(6.0 * u, rows.y0, 22.0 * u, rows.row_h);
        self.paint_button(toggle, if self.find.replace { "\u{25BE}" } else { "\u{25B8}" }, false, self.find.hover == Some(FindButton::ToggleReplace));
        hits.push((toggle, FindButton::ToggleReplace));
        let field_w = (rows.bar.w() * 0.35).clamp(160.0 * u, 420.0 * u);
        let field = RectF::xywh(34.0 * u, rows.y0, field_w, rows.row_h);
        self.paint_bar_field(field, FindButton::FindField);
        hits.push((field, FindButton::FindField));
        let x = self.paint_match_counter(field.r + 8.0 * u, rows);
        let x = self.paint_option_buttons(&mut hits, x, rows);
        self.paint_nav_buttons(&mut hits, x + 6.0 * u, rows);
        hits.push(self.paint_bar_close(rows));
        if self.find.replace {
            self.paint_replace_row(&mut hits, field_w, rows);
        }
        hits
    }

    /// "3 of 12" (or the search error) at `x`. Returns where the next control goes.
    fn paint_match_counter(&mut self, x: f32, rows: &BarRows) -> f32 {
        let ui = self.look.fonts.ui.clone();
        let counter = self.match_counter();
        let color = if self.find.error.is_some() { self.look.pal.error } else { self.look.pal.muted };
        let w = self.text_at(&counter, &ui, x, rows.ty, 180.0 * rows.u, color);
        x + w.max(70.0 * rows.u) + 8.0 * rows.u
    }

    /// Case, whole word, regex and all-tabs toggles. Returns where the next control goes.
    fn paint_option_buttons(&mut self, hits: &mut BarHits, mut x: f32, rows: &BarRows) -> f32 {
        let (ui, u) = (self.look.fonts.ui.clone(), rows.u);
        let options = [
            ("Aa", FindButton::Case, self.find.case),
            ("W", FindButton::Word, self.find.word),
            (".*", FindButton::Regex, self.find.regex),
            ("All tabs", FindButton::AllTabs, self.find.all_tabs),
        ];
        for (label, b, on) in options {
            let w = self.text_width(label, &ui) + 14.0 * u;
            let r = RectF::xywh(x, rows.y0, w.max(28.0 * u), rows.row_h);
            self.paint_button(r, label, on, self.find.hover == Some(b));
            hits.push((r, b));
            x = r.r + 4.0 * u;
        }
        x
    }

    /// Previous and next match.
    fn paint_nav_buttons(&mut self, hits: &mut BarHits, mut x: f32, rows: &BarRows) {
        for (label, b) in [("\u{2191}", FindButton::Prev), ("\u{2193}", FindButton::Next)] {
            let r = RectF::xywh(x, rows.y0, 28.0 * rows.u, rows.row_h);
            self.paint_button(r, label, false, self.find.hover == Some(b));
            hits.push((r, b));
            x = r.r + 4.0 * rows.u;
        }
    }

    /// The close button at the right end of the first row.
    fn paint_bar_close(&mut self, rows: &BarRows) -> (RectF, FindButton) {
        let u = rows.u;
        let r = RectF::xywh(rows.bar.r - 34.0 * u, rows.y0, 26.0 * u, rows.row_h);
        let hover = self.find.hover == Some(FindButton::Close);
        self.paint_button(r, "", false, hover);
        self.draw_x(r, self.look.pal.fg, if hover { self.look.pal.button_hover } else { self.look.pal.button_bg });
        (r, FindButton::Close)
    }

    /// The replace field with Replace and Replace All, below the find field.
    fn paint_replace_row(&mut self, hits: &mut BarHits, field_w: f32, rows: &BarRows) {
        let (ui, u) = (self.look.fonts.ui.clone(), rows.u);
        let y1 = rows.y0 + rows.row_h + 6.0 * u;
        let field = RectF::xywh(34.0 * u, y1, field_w, rows.row_h);
        self.paint_bar_field(field, FindButton::ReplaceField);
        hits.push((field, FindButton::ReplaceField));
        let mut x = field.r + 8.0 * u;
        for (label, b) in [("Replace", FindButton::ReplaceOne), ("Replace All", FindButton::ReplaceAll)] {
            let w = self.text_width(label, &ui) + 16.0 * u;
            let r = RectF::xywh(x, y1, w, rows.row_h);
            self.paint_button(r, label, false, self.find.hover == Some(b));
            hits.push((r, b));
            x = r.r + 4.0 * u;
        }
    }

    /// One of the bar's fields. It is moved out while painting, as `paint_field` borrows
    /// `self`; its accessibility ids are 11 (find), 12 (replace) and 13 (go to line).
    fn paint_bar_field(&mut self, r: RectF, field: FindButton) {
        let (focus, id) = match field {
            FindButton::FindField => (Focus::Find, 11),
            FindButton::ReplaceField => (Focus::Replace, 12),
            _ => (Focus::Goto, 13),
        };
        let Some(slot) = field_slot(&mut self.find, field) else { return };
        let input = std::mem::take(slot);
        self.paint_field(r, &input, self.focus == focus, id);
        if let Some(slot) = field_slot(&mut self.find, field) {
            *slot = input;
        }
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

    /// Draws a one-line field (text, selection, caret); `id` is its accessibility node
    /// (positions are recorded for it).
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
        self.paint_field_selections(t, &l, x0, y0, focused);
        self.surface.draw_layout(&self.dw, &l, x0, y0, self.look.pal.fg, &self.look.slots);
        let line_h = self.look.fonts.ui_m.line_h;
        self.uia.fields.push((id, RectF::new(inner.l, y0, inner.r, y0 + line_h), char_edges(&text, &l, x0)));
        if focused {
            let (cx, _, _) = gfx::hit_position(&l, utf16_len(&text, t.ed.primary().head), false);
            let caret = RectF::xywh(x0 + cx, y0, self.caret_width().max(1.5), line_h);
            self.surface.fill(caret, self.look.pal.caret);
            self.uia.field_caret = Some(caret);
        }
        self.surface.pop_clip();
    }

    /// Selection backgrounds, and the selected text in the selection foreground.
    fn paint_field_selections(&mut self, t: &TextInput, l: &IDWriteTextLayout, x0: f32, y0: f32, focused: bool) {
        let text = t.text();
        let fill = if focused { self.look.pal.selection } else { self.look.pal.selection_inactive };
        for s in t.ed.selections().iter().filter(|s| !s.is_empty()) {
            let (a, b) = (utf16_len(&text, s.start()), utf16_len(&text, s.end()));
            for rr in gfx::range_rects(l, a, b - a) {
                self.surface.fill(RectF::new(x0 + rr.l, y0 + rr.t, x0 + rr.r, y0 + rr.b), fill);
            }
            gfx::set_effect(&self.dw, l, crate::syntax::Tok::Selected as usize, a, b - a);
        }
    }
}

/// The text field of the find state behind a bar field button.
fn field_slot(find: &mut FindState, field: FindButton) -> Option<&mut TextInput> {
    match field {
        FindButton::FindField => Some(&mut find.find),
        FindButton::ReplaceField => Some(&mut find.repl),
        _ => find.goto.as_mut(),
    }
}

/// UTF-16 length of the first `chars` characters of `text`.
fn utf16_len(text: &str, chars: usize) -> u32 {
    text.chars().take(chars).map(|ch| ch.len_utf16() as u32).sum()
}

/// Exact x of every character edge (the first 2000 characters), for UI Automation.
fn char_edges(text: &str, l: &IDWriteTextLayout, x0: f32) -> Vec<f32> {
    let mut xs = Vec::with_capacity(text.len() + 1);
    let mut u = 0u32;
    xs.push(x0 + gfx::hit_position(l, 0, false).0);
    for ch in text.chars().take(2000) {
        u += ch.len_utf16() as u32;
        xs.push(x0 + gfx::hit_position(l, u, false).0);
    }
    xs
}
