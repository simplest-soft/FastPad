//! The editor frame: line layout with syntax colours, then the row steps (`editor_rows`),
//! carets, line numbers and scroll bars.

use super::editor_rows::{Frame, RowInputs, changed_rows, clear_rows, fully_visible, paint_current_line, paint_matches, paint_selections, paint_text, row_signatures};
use super::{HIGHLIGHT_BUDGET, RowMemo, TEXT_PAD, hash_of};
use crate::app::logic;
use crate::app::settings_file::Mark;
use crate::app::{App, Focus, Geom};
use crate::editor::{Editor, Selection};
use crate::syntax::{Highlighter, Span};
use crate::ui::editor_view::{LayoutParams, Metrics, Placed, long_cols};
use crate::ui::gfx::RectF;
use ropey::Rope;
use std::rc::Rc;

/// What one editor frame shows, gathered once the visible lines are laid out.
struct EditorState {
    g: Geom,
    m: Metrics,
    rope: Rope,
    scroll: f64,
    scroll_x: f32,
    wrap_cols: Option<usize>,
    /// Left of the text (scrolled) and top of the text area.
    tx: f32,
    ty: f32,
    sels: Vec<Selection>,
    primary: Selection,
    /// Lines holding an empty caret, and lines holding any caret.
    caret_lines: Vec<usize>,
    active_lines: Vec<usize>,
    focused: bool,
    placed: Vec<Placed>,
    /// Unknown keys of settings.json, underlined.
    marks: Rc<Vec<Mark>>,
}

impl EditorState {
    /// First and last character on screen.
    fn visible_chars(&self) -> (usize, usize) {
        let start = self.placed.first().map(|p| p.start_char).unwrap_or(0);
        let end = self.placed.last().map(|p| p.start_char + p.entry.chars + 1).unwrap_or(0);
        (start, end)
    }
}

impl App {
    pub fn paint_editor(&mut self) {
        let marks = self.settings_marks();
        self.layout_visible_lines();
        let st = self.editor_state(marks);
        let dirty = self.paint_editor_rows(&st);
        self.place_carets(&st);
        if self.settings.line_numbers {
            self.paint_line_numbers(&st, &dirty);
        }
        self.paint_editor_scroll_bars(&st);
    }

    /// Lays out the lines on screen with their syntax colours. While highlighting has not
    /// caught up, lines are laid out plain and a timer asks for another frame.
    fn layout_visible_lines(&mut self) {
        let metrics = self.look.fonts.m;
        let wrap_width = self.wrap_width();
        let text_h = self.geom.text.h();
        let doc = &self.ws.docs.as_slice()[self.ws.docs.active()];
        let (rope, scroll) = (doc.editor.rope.clone(), doc.view.scroll_line);
        let selected = selected_ranges(&doc.editor);
        let params = LayoutParams { dw: &self.dw, fmt: &self.look.fonts.editor, metrics, wrap_width, tab_width: doc.editor.tab_width };
        let mut highlighter = if self.settings.syntax_highlighting { self.ws.hl.get_mut(&doc.id) } else { None };
        let mut need_more = false;
        let mut spans_for = |first: usize, lines: &[String]| -> Vec<Vec<Span>> {
            let spans = highlighted_spans(highlighter.as_deref_mut(), &rope, first, lines, &mut need_more);
            show_selected_text(spans, &rope, first, lines, &selected)
        };
        self.view.layout(&params, &rope, scroll, text_h, self.look.font_gen, &mut spans_for);
        if need_more {
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::SetTimer(Some(self.hwnd), crate::app::TIMER_HIGHLIGHT, 1, None);
            }
        }
    }

    fn editor_state(&self, marks: Rc<Vec<Mark>>) -> EditorState {
        let g = self.geom.clone();
        let m = self.look.fonts.m;
        let doc = self.doc();
        let rope = doc.editor.rope.clone();
        let scroll_x = if self.wrap_on() { 0.0 } else { doc.view.scroll_x };
        let sels = doc.editor.selections().to_vec();
        let caret_lines = sels.iter().filter(|s| s.is_empty()).map(|s| rope.char_to_line(s.head)).collect();
        let active_lines = sels.iter().map(|s| rope.char_to_line(s.head)).collect();
        EditorState {
            tx: g.text.l + TEXT_PAD - scroll_x,
            ty: g.text.t,
            wrap_cols: long_cols(self.wrap_width(), &m),
            scroll: doc.view.scroll_line,
            primary: doc.editor.primary(),
            focused: self.focus == Focus::Editor && self.focused,
            placed: self.view.placed.clone(),
            g,
            m,
            rope,
            scroll_x,
            sels,
            caret_lines,
            active_lines,
            marks,
        }
    }

    /// Draws the rows: all of them, or only those that changed since the last frame (GDI keeps
    /// the previous frame in its bitmap; Direct2D does not). After a vertical scroll by whole
    /// device pixels, kept rows are moved with ScrollDC instead. Returns the rows drawn.
    fn paint_editor_rows(&mut self, st: &EditorState) -> Vec<bool> {
        let matches = (self.find.open && !self.find.matches.is_empty()).then_some(&self.find.matches[..]);
        let global = self.editor_frame_signature(st);
        let inputs = RowInputs { sels: &st.sels, primary: st.primary, matches, marks: &st.marks, caret_lines: &st.caret_lines, active_lines: &st.active_lines };
        let sigs = row_signatures(&st.placed, &inputs);
        let text_h = st.g.text.h();
        let tail = st.placed.last().map(|p| p.y + p.entry.height(&st.m)).unwrap_or(0.0);
        let memo = if self.surface.is_d2d() { None } else { self.row_memo.take().filter(|mm| mm.global == global) };
        let (dirty, shift) = changed_rows(memo.as_ref(), &st.placed, &sigs, &st.m, self.scale, text_h);
        let f = Frame { g: &st.g, m: st.m, tx: st.tx, ty: st.ty, scale: self.scale, wrap_cols: st.wrap_cols, placed: &st.placed, dirty: &dirty, visible: st.visible_chars() };
        let pal = &self.look.pal;
        let s = &mut self.surface;
        clear_rows(s, &f, memo.as_ref(), shift, tail, pal);
        s.push_clip(st.g.text);
        if self.settings.highlight_current_line {
            paint_current_line(s, &f, &st.caret_lines, pal.current_line);
        }
        if let Some(ms) = matches {
            paint_matches(s, &f, ms, st.primary, pal);
        }
        // Selections, outlined while the editor has focus.
        let (fill, border) = if st.focused { (pal.selection, pal.selection_border) } else { (pal.selection_inactive, pal.selection_border_inactive) };
        paint_selections(s, &f, &st.sels, fill, border);
        // Text, clipped to its row so a redrawn row never paints over a row that is kept.
        paint_text(s, &f, &self.dw, &self.look, &st.marks, st.scroll_x);
        s.pop_clip();
        if !self.surface.is_d2d() {
            let rows = st.placed.iter().zip(&sigs).map(|(p, sig)| (p.y.to_bits(), *sig, fully_visible(p, &st.m, text_h))).collect();
            self.row_memo = Some(RowMemo { global, rows, tail: tail.to_bits() });
        }
        dirty
    }

    /// Everything that affects every row: geometry, scroll, fonts, palette, settings, document.
    fn editor_frame_signature(&self, st: &EditorState) -> u64 {
        let g = &st.g;
        hash_of(&format!(
            "{:?}|{:?}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{}",
            g.editor,
            g.gutter,
            g.text,
            g.preview_button,
            st.scroll_x.to_bits(),
            self.look.font_gen,
            self.scale,
            self.settings.line_numbers,
            self.settings.highlight_current_line,
            st.focused,
            self.look.pal,
            st.m,
            self.doc().id,
        ))
    }

    /// Caret rectangles (clipped to the text area), drawn by the blink step.
    fn place_carets(&mut self, st: &EditorState) {
        if !st.focused && !self.mouse.selecting {
            return;
        }
        let text = st.g.text;
        for sel in &st.sels {
            let Some((x, y, h)) = self.view.caret_xy(&st.rope, sel.head, &st.m, st.wrap_cols) else { continue };
            let cw = self.caret_width().max(2.0);
            let r = RectF::xywh(st.tx + x - cw / 2.0, st.ty + y, cw, h);
            if r.r >= text.l && r.l <= text.r && r.b > text.t && r.t < text.b {
                self.caret_rects.push(RectF::new(r.l.max(text.l), r.t.max(text.t), r.r.min(text.r), r.b.min(text.b)));
            }
        }
    }

    /// Line numbers of the rows drawn; lines with a caret are emphasised.
    fn paint_line_numbers(&mut self, st: &EditorState, dirty: &[bool]) {
        let fmt = self.look.fonts.editor.clone();
        let gutter = st.g.gutter;
        self.surface.push_clip(gutter);
        for p in st.placed.iter().zip(dirty).filter(|(_, d)| **d).map(|(p, _)| p) {
            let num = (p.line + 1).to_string();
            let color = if st.active_lines.contains(&p.line) { self.look.pal.gutter_fg_active } else { self.look.pal.gutter_fg };
            let w = self.text_width(&num, &fmt);
            self.text_at(&num, &fmt, gutter.r - 12.0 - w, st.ty + p.y, 100_000.0, color);
        }
        self.surface.pop_clip();
    }

    fn paint_editor_scroll_bars(&mut self, st: &EditorState) {
        let total = st.rope.len_lines().saturating_sub(1) as f64;
        let visible = (st.g.text.h() / st.m.line_h) as f64;
        self.paint_vscroll(st.g.vscroll, st.scroll, total, visible);
        if let Some(track) = st.g.hscroll {
            let content = self.view.max_width + TEXT_PAD * 2.0 + st.m.char_w * 4.0;
            self.paint_hscroll(track, st.scroll_x, content, st.g.text.w());
        }
    }
}

/// Char ranges of the non-empty selections.
fn selected_ranges(editor: &Editor) -> Vec<(usize, usize)> {
    editor.selections().iter().filter(|s| !s.is_empty()).map(|s| (s.start(), s.end())).collect()
}

/// Syntax spans of `lines`, the first being line `first`. Empty for plain text, and while
/// highlighting has not caught up with `first` (then `need_more` is set).
fn highlighted_spans(highlighter: Option<&mut Highlighter>, rope: &Rope, first: usize, lines: &[String], need_more: &mut bool) -> Vec<Vec<Span>> {
    let Some(h) = highlighter else { return Vec::new() };
    if h.lang == crate::syntax::Lang::Plain {
        return Vec::new();
    }
    if !h.catch_up(rope, first, HIGHLIGHT_BUDGET) {
        *need_more = true;
        return Vec::new();
    }
    match h.state_at(rope, first) {
        Some(state) => {
            let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
            h.highlight_lines(&refs, state)
        }
        None => Vec::new(),
    }
}

/// Selected text is drawn in the selection foreground (see `Tok::Selected`).
fn show_selected_text(spans: Vec<Vec<Span>>, rope: &Rope, first: usize, lines: &[String], selected: &[(usize, usize)]) -> Vec<Vec<Span>> {
    if selected.is_empty() {
        return spans;
    }
    spans
        .into_iter()
        .enumerate()
        .map(|(i, line_spans)| {
            if line_spans.is_empty() {
                return line_spans;
            }
            let line_start = rope.line_to_char((first + i).min(rope.len_lines().saturating_sub(1)));
            let ranges = selected_bytes_of_line(&lines[i], line_start, selected);
            if ranges.is_empty() { line_spans } else { logic::overlay_selected(&line_spans, &ranges) }
        })
        .collect()
}

/// Byte ranges of `text` (the line starting at char `line_start`) covered by `selected`.
fn selected_bytes_of_line(text: &str, line_start: usize, selected: &[(usize, usize)]) -> Vec<(u32, u32)> {
    let line_end = line_start + text.chars().count();
    let byte_at = |c: usize| text.char_indices().nth(c).map(|(b, _)| b).unwrap_or(text.len()) as u32;
    selected.iter().filter(|&&(a, b)| a < line_end && b > line_start).map(|&(a, b)| (byte_at(a.max(line_start) - line_start), byte_at(b.min(line_end) - line_start))).collect()
}
