//! The editor frame: line layout with syntax colours, then the row steps (`editor_rows`),
//! carets, line numbers and scroll bars.

use super::editor_rows::{Frame, RowInputs, changed_rows, clear_rows, fully_visible, paint_current_line, paint_matches, paint_selections, paint_text, row_signatures};
use super::{HIGHLIGHT_BUDGET, RowMemo, TEXT_PAD, hash_of};
use crate::app::logic;
use crate::app::{App, Focus};
use crate::syntax::Span;
use crate::ui::editor_view::{LayoutParams, long_cols};
use crate::ui::gfx::RectF;

impl App {
    pub fn paint_editor(&mut self) {
        let g = self.geom.clone();
        let m = self.look.fonts.m;
        let idx = self.ws.docs.active();
        let id = self.ws.docs.as_slice()[idx].id;
        let rope = self.ws.docs.as_slice()[idx].editor.rope.clone();
        let scroll = self.ws.docs.as_slice()[idx].view.scroll_line;
        let scroll_x = if self.wrap_on() { 0.0 } else { self.ws.docs.as_slice()[idx].view.scroll_x };
        let wrap = self.wrap_width();
        let wrap_cols = long_cols(wrap, &m);
        let syntax_on = self.settings.syntax_highlighting;
        let mut need_more = false;
        // Unknown keys of settings.json, underlined.
        let marks = self.settings_marks();
        {
            let params = LayoutParams { dw: &self.dw, fmt: &self.look.fonts.editor, metrics: m, wrap_width: wrap, tab_width: self.doc().editor.tab_width };
            let mut hl = if syntax_on { self.ws.hl.get_mut(&id) } else { None };
            let selected: Vec<(usize, usize)> = self.ws.docs.as_slice()[idx].editor.selections().iter().filter(|s| !s.is_empty()).map(|s| (s.start(), s.end())).collect();
            let mut spans_for_lines = |first: usize, lines: &[String]| -> Vec<Vec<Span>> {
                let Some(h) = hl.as_deref_mut() else { return Vec::new() };
                if h.lang == crate::syntax::Lang::Plain {
                    return Vec::new();
                }
                if !h.catch_up(&rope, first, HIGHLIGHT_BUDGET) {
                    need_more = true;
                    return Vec::new();
                }
                match h.state_at(&rope, first) {
                    Some(st) => {
                        let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                        h.highlight_lines(&refs, st)
                    }
                    None => Vec::new(),
                }
            };
            let mut spans_for = |first: usize, lines: &[String]| -> Vec<Vec<Span>> {
                let spans = spans_for_lines(first, lines);
                if selected.is_empty() {
                    return spans;
                }
                // Selected text is drawn in the selection foreground (see `Tok::Selected`).
                spans
                    .into_iter()
                    .enumerate()
                    .map(|(i, line_spans)| {
                        if line_spans.is_empty() {
                            return line_spans;
                        }
                        let text = &lines[i];
                        let ls = rope.line_to_char((first + i).min(rope.len_lines().saturating_sub(1)));
                        let le = ls + text.chars().count();
                        let byte_at = |c: usize| text.char_indices().nth(c).map(|(b, _)| b).unwrap_or(text.len()) as u32;
                        let ranges: Vec<(u32, u32)> =
                            selected.iter().filter(|&&(a, b)| a < le && b > ls).map(|&(a, b)| (byte_at(a.max(ls) - ls), byte_at(b.min(le) - ls))).collect();
                        if ranges.is_empty() { line_spans } else { logic::overlay_selected(&line_spans, &ranges) }
                    })
                    .collect()
            };
            self.view.layout(&params, &rope, scroll, g.text.h(), self.look.font_gen, &mut spans_for);
        }
        if need_more {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_HIGHLIGHT, 1, None);
            }
        }
        let tx = g.text.l + TEXT_PAD - scroll_x;
        let ty = g.text.t;
        let ed = &self.ws.docs.as_slice()[idx].editor;
        let sels: Vec<crate::editor::Selection> = ed.selections().to_vec();
        let primary_sel = ed.primary();
        let caret_lines: Vec<usize> = sels.iter().filter(|s| s.is_empty()).map(|s| rope.char_to_line(s.head)).collect();
        let active_lines: Vec<usize> = sels.iter().map(|s| rope.char_to_line(s.head)).collect();
        let focused_editor = self.focus == Focus::Editor && self.focused;
        let placed = self.view.placed.clone();
        let vis_start = placed.first().map(|p| p.start_char).unwrap_or(0);
        let vis_end = placed.last().map(|p| p.start_char + p.entry.chars + 1).unwrap_or(0);
        let matches = (self.find.open && !self.find.matches.is_empty()).then_some(&self.find.matches[..]);

        // Which rows must be drawn: all of them, or only those that changed since the last
        // frame (GDI keeps the previous frame in its bitmap; Direct2D does not). After a
        // vertical scroll by whole device pixels, kept rows are moved with ScrollDC instead.
        let global = hash_of(&format!(
            "{:?}|{:?}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{}",
            g.editor,
            g.gutter,
            g.text,
            g.preview_button,
            scroll_x.to_bits(),
            self.look.font_gen,
            self.scale,
            self.settings.line_numbers,
            self.settings.highlight_current_line,
            focused_editor,
            self.look.pal,
            m,
            self.ws.docs.as_slice()[idx].id,
        ));
        let inputs = RowInputs { sels: &sels, primary: primary_sel, matches, marks: &marks, caret_lines: &caret_lines, active_lines: &active_lines };
        let sigs = row_signatures(&placed, &inputs);
        let text_h = g.text.h();
        let tail = placed.last().map(|p| p.y + p.entry.height(&m)).unwrap_or(0.0);
        let memo = if self.surface.is_d2d() { None } else { self.row_memo.take().filter(|mm| mm.global == global) };
        let (dirty, shift) = changed_rows(memo.as_ref(), &placed, &sigs, &m, self.scale, text_h);
        let f = Frame { g: &g, m, tx, ty, scale: self.scale, wrap_cols, placed: &placed, dirty: &dirty, visible: (vis_start, vis_end) };
        let pal = &self.look.pal;
        let s = &mut self.surface;
        clear_rows(s, &f, memo.as_ref(), shift, tail, pal);
        s.push_clip(g.text);
        if self.settings.highlight_current_line {
            paint_current_line(s, &f, &caret_lines, pal.current_line);
        }
        if let Some(ms) = matches {
            paint_matches(s, &f, ms, primary_sel, pal);
        }
        // Selections, outlined while the editor has focus.
        let (fill, border) = if focused_editor { (pal.selection, pal.selection_border) } else { (pal.selection_inactive, pal.selection_border_inactive) };
        paint_selections(s, &f, &sels, fill, border);
        // Text, clipped to its row so a redrawn row never paints over a row that is kept.
        paint_text(s, &f, &self.dw, &self.look, &marks, scroll_x);
        s.pop_clip();
        // Carets.
        if focused_editor || self.mouse.selecting {
            for sel in &sels {
                if let Some((x, y, h)) = self.view.caret_xy(&rope, sel.head, &m, wrap_cols) {
                    let cw = self.caret_width().max(2.0);
                    let r = RectF::xywh(tx + x - cw / 2.0, ty + y, cw, h);
                    if r.r >= g.text.l && r.l <= g.text.r && r.b > g.text.t && r.t < g.text.b {
                        self.caret_rects.push(RectF::new(r.l.max(g.text.l), r.t.max(g.text.t), r.r.min(g.text.r), r.b.min(g.text.b)));
                    }
                }
            }
        }
        // Gutter: line numbers.
        if self.settings.line_numbers {
            let fmt = self.look.fonts.editor.clone();
            self.surface.push_clip(g.gutter);
            for p in placed.iter().zip(&dirty).filter(|(_, d)| **d).map(|(p, _)| p) {
                let num = (p.line + 1).to_string();
                let c = if active_lines.contains(&p.line) { self.look.pal.gutter_fg_active } else { self.look.pal.gutter_fg };
                let w = self.text_width(&num, &fmt);
                self.text_at(&num, &fmt, g.gutter.r - 12.0 - w, ty + p.y, 100_000.0, c);
            }
            self.surface.pop_clip();
        }
        if !self.surface.is_d2d() {
            let rows = placed.iter().zip(&sigs).map(|(p, sig)| (p.y.to_bits(), *sig, fully_visible(p, &m, text_h))).collect();
            self.row_memo = Some(RowMemo { global, rows, tail: tail.to_bits() });
        }
        // Scrollbars.
        let total = rope.len_lines().saturating_sub(1) as f64;
        let visible = (g.text.h() / m.line_h) as f64;
        self.paint_vscroll(g.vscroll, scroll, total, visible);
        if let Some(hs) = g.hscroll {
            let content = self.view.max_width + TEXT_PAD * 2.0 + m.char_w * 4.0;
            self.paint_hscroll(hs, scroll_x, content, g.text.w());
        }
    }
}
