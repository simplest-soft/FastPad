//! Virtualized text view: lays out only the visible lines, hit-tests and maps positions.
//! Lines over `LONG_LINE` chars use a monospace grid instead of a full text layout.

use super::gfx::{self, Dw, RectF};
use crate::syntax::Span;
use ropey::Rope;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use windows::Win32::Graphics::DirectWrite::*;

pub const LONG_LINE: usize = 4096;

/// Returns lexer spans for consecutive lines starting at the given line.
pub type SpansFor<'a> = dyn FnMut(usize, &[String]) -> Vec<Vec<Span>> + 'a;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub line_h: f32,
    pub char_w: f32,
    pub baseline: f32,
}

/// A laid-out line.
pub struct LineEntry {
    pub text: String,
    pub layout: Option<IDWriteTextLayout>,
    /// UTF-16 offset of each char (len = chars + 1); `None` when chars == UTF-16 units.
    pub u16_of_char: Option<Vec<u32>>,
    pub chars: usize,
    pub rows: u32,
    pub width: f32,
    pub long: bool,
    /// Unique per built entry: lets the painter know a row still shows the same layout.
    pub serial: u64,
}

static NEXT_SERIAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_serial() -> u64 {
    NEXT_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl LineEntry {
    pub fn height(&self, m: &Metrics) -> f32 {
        self.rows.max(1) as f32 * m.line_h
    }
    pub fn to_u16(&self, ch: usize) -> u32 {
        match &self.u16_of_char {
            None => ch.min(self.chars) as u32,
            Some(v) => v[ch.min(self.chars)],
        }
    }
    pub fn to_char(&self, u: u32) -> usize {
        match &self.u16_of_char {
            None => (u as usize).min(self.chars),
            Some(v) => match v.binary_search(&u) {
                Ok(i) => i,
                Err(i) => i.min(self.chars),
            },
        }
    }
}

/// A line placed in the viewport.
#[derive(Clone)]
pub struct Placed {
    pub line: usize,
    /// Top, relative to the text area.
    pub y: f32,
    pub entry: Rc<LineEntry>,
    /// Lexer spans (byte ranges) the layout was coloured with.
    pub start_char: usize,
}

pub struct LayoutParams<'a> {
    pub dw: &'a Dw,
    pub fmt: &'a IDWriteTextFormat,
    pub metrics: Metrics,
    pub wrap_width: Option<f32>,
    pub tab_width: usize,
}

#[derive(Default)]
pub struct EditorView {
    cache: HashMap<u64, Rc<LineEntry>>,
    next_cache: HashMap<u64, Rc<LineEntry>>,
    pub placed: Vec<Placed>,
    pub max_width: f32,
}

fn key(text: &str, spans: &[Span], wrap: Option<f32>, gen_: u64) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    for s in spans {
        (s.start, s.end, s.tok as u8).hash(&mut h);
    }
    wrap.map(|w| w.to_bits()).hash(&mut h);
    gen_.hash(&mut h);
    h.finish()
}

/// Line text without its line ending.
pub fn line_text(rope: &Rope, line: usize) -> String {
    if line >= rope.len_lines() {
        return String::new();
    }
    let l = rope.line(line);
    let mut s = String::with_capacity(l.len_bytes());
    for c in l.chunks() {
        s.push_str(c);
    }
    while s.ends_with('\n') || s.ends_with('\r') {
        s.pop();
    }
    s
}

impl EditorView {
    pub fn clear(&mut self) {
        self.cache.clear();
        self.next_cache.clear();
        self.placed.clear();
        self.max_width = 0.0;
    }

    /// Returns the entry for a line (cached by content, colours, wrap width and font generation).
    pub fn entry(&mut self, p: &LayoutParams, text: String, spans: &[Span], gen_: u64) -> Rc<LineEntry> {
        let k = key(&text, spans, p.wrap_width, gen_ ^ ((p.tab_width as u64) << 56));
        if let Some(e) = self.next_cache.get(&k).or_else(|| self.cache.get(&k))
            && e.text == text
        {
            let e = e.clone();
            self.next_cache.insert(k, e.clone());
            return e;
        }
        let e = Rc::new(build_entry(p, text, spans));
        self.next_cache.insert(k, e.clone());
        e
    }

    /// Lays out the lines visible from `scroll_line` in a viewport of `height`.
    /// `spans_for(first_line, count)` returns lexer spans for consecutive lines.
    pub fn layout(&mut self, p: &LayoutParams, rope: &Rope, scroll_line: f64, height: f32, gen_: u64, spans_for: &mut SpansFor) {
        let total = rope.len_lines();
        let first = (scroll_line.floor() as usize).min(total.saturating_sub(1));
        let frac = (scroll_line - first as f64).clamp(0.0, 0.999) as f32;
        // Estimate how many lines we need (at least one screen of single-row lines).
        let est = (height / p.metrics.line_h).ceil() as usize + 2;
        let mut texts: Vec<String> = Vec::with_capacity(est);
        for l in first..(first + est).min(total) {
            texts.push(line_text(rope, l));
        }
        let spans = spans_for(first, &texts);
        self.placed.clear();
        let mut y = 0.0f32;
        let mut idx = 0;
        let mut line = first;
        let mut first_entry_height = None;
        // Every entry is at least one line high, so the estimated lines always fill the height.
        while line < total && idx < texts.len() {
            let (text, sp) = (std::mem::take(&mut texts[idx]), spans.get(idx).cloned().unwrap_or_default());
            let start_char = rope.line_to_char(line);
            let e = self.entry(p, text, &sp, gen_);
            let h = e.height(&p.metrics);
            if first_entry_height.is_none() {
                first_entry_height = Some(h);
                y = -(frac * h);
            }
            self.max_width = self.max_width.max(e.width);
            self.placed.push(Placed { line, y, entry: e, start_char });
            y += h;
            idx += 1;
            line += 1;
            if y >= height {
                break;
            }
        }
        self.cache = std::mem::take(&mut self.next_cache);
    }

    pub fn placed_line(&self, line: usize) -> Option<&Placed> {
        self.placed.iter().find(|p| p.line == line)
    }

    /// Caret rectangle (x, y, h) of char `pos` relative to the text area origin (unscrolled x).
    pub fn caret_xy(&self, rope: &Rope, pos: usize, m: &Metrics, wrap_cols: Option<usize>) -> Option<(f32, f32, f32)> {
        let line = rope.char_to_line(pos.min(rope.len_chars()));
        let p = self.placed_line(line)?;
        let col = pos - p.start_char;
        Some(entry_caret(&p.entry, col, m, wrap_cols, p.y))
    }

    /// Char position at (x, y) relative to the text area origin (x already includes scroll).
    pub fn pos_at(&self, rope: &Rope, x: f32, y: f32, m: &Metrics, wrap_cols: Option<usize>) -> usize {
        if self.placed.is_empty() {
            return 0;
        }
        let p = if y < self.placed[0].y { &self.placed[0] } else { self.placed.iter().rev().find(|p| p.y <= y).unwrap() };
        let ly = (y - p.y).clamp(0.0, p.entry.height(m) - 0.5);
        let col = entry_hit(&p.entry, x, ly, m, wrap_cols);
        let pos = p.start_char + col;
        pos.min(rope.len_chars())
    }

    /// Total height of placed lines below the top of the area.
    pub fn bottom(&self, m: &Metrics) -> f32 {
        self.placed.last().map(|p| p.y + p.entry.height(m)).unwrap_or(0.0)
    }
}

/// Builds a line entry: a text layout (wrapped or not) or a long-line grid entry.
pub fn build_entry(p: &LayoutParams, text: String, spans: &[Span]) -> LineEntry {
    let chars = text.chars().count();
    if chars > LONG_LINE {
        return long_entry(p, text, chars);
    }
    let u16s: Vec<u16> = text.encode_utf16().collect();
    let u16_of_char = if u16s.len() == chars { None } else { Some(u16_offsets_of_chars(&text, chars)) };
    let m = p.metrics;
    let layout = p.dw.layout(&u16s, p.fmt, p.wrap_width.unwrap_or(1_000_000.0), m.line_h * 4.0).ok();
    let (width, rows) = match &layout {
        Some(l) => {
            set_up_line_layout(p, l);
            colour_spans(p.dw, l, &text, spans);
            let mt = gfx::layout_metrics(l);
            (mt.widthIncludingTrailingWhitespace, mt.lineCount.max(1))
        }
        None => (0.0, 1),
    };
    LineEntry { text, layout, u16_of_char, chars, rows, width, long: false, serial: next_serial() }
}

/// A line too long for a layout: drawn on the monospace grid, in rows of whole columns when
/// wrapping.
fn long_entry(p: &LayoutParams, text: String, chars: usize) -> LineEntry {
    let m = p.metrics;
    let rows = match p.wrap_width {
        Some(w) => {
            let cols = ((w / m.char_w).floor() as usize).max(1);
            chars.div_ceil(cols).max(1) as u32
        }
        None => 1,
    };
    LineEntry { width: chars as f32 * m.char_w, text, layout: None, u16_of_char: None, chars, rows, long: true, serial: next_serial() }
}

/// UTF-16 offset of each char of `text` (`chars` + 1 entries).
fn u16_offsets_of_chars(text: &str, chars: usize) -> Vec<u32> {
    let mut v = Vec::with_capacity(chars + 1);
    let mut acc = 0u32;
    for c in text.chars() {
        v.push(acc);
        acc += c.len_utf16() as u32;
    }
    v.push(acc);
    v
}

/// Tab stops, wrapping and the uniform line spacing of the editor.
fn set_up_line_layout(p: &LayoutParams, l: &IDWriteTextLayout) {
    let m = p.metrics;
    unsafe {
        let _ = l.SetIncrementalTabStop(m.char_w * p.tab_width.max(1) as f32);
        if p.wrap_width.is_some() {
            let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        }
        let _ = l.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, m.line_h, m.baseline);
    }
}

/// Colours: byte spans of `text` become UTF-16 ranges of the layout.
fn colour_spans(dw: &Dw, l: &IDWriteTextLayout, text: &str, spans: &[Span]) {
    if spans.is_empty() {
        return;
    }
    let b2u = byte_to_u16_table(text);
    for s in spans {
        let a = b2u[(s.start as usize).min(text.len())];
        let b = b2u[(s.end as usize).min(text.len())];
        if b > a {
            gfx::set_effect(dw, l, s.tok as usize, a, b - a);
        }
    }
}

/// UTF-16 offset for each byte offset of `s` (len + 1 entries).
pub fn byte_to_u16_table(s: &str) -> Vec<u32> {
    let mut v = vec![0u32; s.len() + 1];
    let mut acc = 0u32;
    for (i, c) in s.char_indices() {
        for k in 0..c.len_utf8() {
            v[i + k] = acc;
        }
        acc += c.len_utf16() as u32;
    }
    v[s.len()] = acc;
    v
}

/// Columns per row of a long line in wrap mode.
pub fn long_cols(wrap_width: Option<f32>, m: &Metrics) -> Option<usize> {
    wrap_width.map(|w| ((w / m.char_w).floor() as usize).max(1))
}

/// Caret (x, y, h) of column `col` in an entry placed at `top`.
pub fn entry_caret(e: &LineEntry, col: usize, m: &Metrics, wrap_cols: Option<usize>, top: f32) -> (f32, f32, f32) {
    let col = col.min(e.chars);
    if e.long {
        return match wrap_cols {
            Some(c) => {
                let row = if col == e.chars && col > 0 && col.is_multiple_of(c) { col / c - 1 } else { col / c };
                let x = (col - row * c) as f32 * m.char_w;
                (x, top + row as f32 * m.line_h, m.line_h)
            }
            None => (col as f32 * m.char_w, top, m.line_h),
        };
    }
    match &e.layout {
        Some(l) => {
            let (x, y, _) = gfx::hit_position(l, e.to_u16(col), false);
            (x, top + y, m.line_h)
        }
        None => (0.0, top, m.line_h),
    }
}

/// Column at (x, y) within an entry (y relative to its top).
pub fn entry_hit(e: &LineEntry, x: f32, y: f32, m: &Metrics, wrap_cols: Option<usize>) -> usize {
    if e.long {
        let col_in_row = ((x / m.char_w) + 0.5).floor().max(0.0) as usize;
        return match wrap_cols {
            Some(c) => {
                let row = (y / m.line_h).floor().max(0.0) as usize;
                (row * c + col_in_row.min(c)).min(e.chars)
            }
            None => col_in_row.min(e.chars),
        };
    }
    match &e.layout {
        Some(l) => {
            let (u, _) = gfx::hit_point(l, x, y);
            e.to_char(u)
        }
        None => 0,
    }
}

/// Selection rectangles for columns [a, b) of an entry (relative to its top-left).
pub fn entry_range_rects(e: &LineEntry, a: usize, b: usize, m: &Metrics, wrap_cols: Option<usize>) -> Vec<RectF> {
    let (a, b) = (a.min(e.chars), b.min(e.chars));
    if b <= a {
        return Vec::new();
    }
    if e.long {
        return match wrap_cols {
            Some(c) => {
                let mut v = Vec::new();
                let mut s = a;
                while s < b {
                    let row = s / c;
                    let row_end = ((row + 1) * c).min(b);
                    v.push(RectF::xywh((s - row * c) as f32 * m.char_w, row as f32 * m.line_h, (row_end - s) as f32 * m.char_w, m.line_h));
                    s = row_end;
                }
                v
            }
            None => vec![RectF::xywh(a as f32 * m.char_w, 0.0, (b - a) as f32 * m.char_w, m.line_h)],
        };
    }
    match &e.layout {
        Some(l) => {
            let ua = e.to_u16(a);
            let ub = e.to_u16(b);
            gfx::range_rects(l, ua, ub - ua)
                .into_iter()
                .map(|r| {
                    // Snap rows to the uniform line grid.
                    let row = (r.t / m.line_h).round();
                    RectF::xywh(r.l, row * m.line_h, r.w(), m.line_h)
                })
                .collect()
        }
        None => Vec::new(),
    }
}
