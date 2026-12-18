//! Laying out blocks: runs of styled text, headings, paragraphs, code, lists and quotes.

use super::table::style_fonts;
use super::{BODY, Builder, Fill, PItem};
use crate::markdown::{Block, ListItem, Node, Run};
use crate::syntax::Tok;
use crate::ui::gfx::{self, Color, RectF};
use crate::ui::theme::{SLOT_FG, SLOT_LINK, SLOT_MUTED};
use windows::Win32::Graphics::DirectWrite::*;

impl Builder<'_> {
    /// Lays out runs; returns the layout and its height.
    pub(super) fn runs(&mut self, runs: &[Run], fmt: &IDWriteTextFormat, x: f32, y: f32, w: f32, default: Color) -> f32 {
        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
        let start = self.note_text(&text);
        let Ok(l) = self.dw.layout_str(&text, fmt, w, 100_000.0) else { return 0.0 };
        style_fonts(&l, runs, &self.mono_family);
        let mut pos = 0u32;
        let mut link_ranges = Vec::new();
        for r in runs {
            let len = r.text.encode_utf16().count() as u32;
            let range = DWRITE_TEXT_RANGE { startPosition: pos, length: len };
            unsafe {
                if r.strike {
                    let _ = l.SetStrikethrough(true, range);
                }
                if r.code {
                    gfx::set_effect(self.dw, &l, Tok::Code as usize, pos, len);
                }
                if let Some(u) = &r.link {
                    let _ = l.SetUnderline(true, range);
                    gfx::set_effect(self.dw, &l, SLOT_LINK, pos, len);
                    link_ranges.push((pos, len, u.clone()));
                }
            }
            pos += len;
        }
        let units: Vec<u16> = text.encode_utf16().collect();
        for (p, n, u) in link_ranges {
            let name = String::from_utf16_lossy(&units[p as usize..(p + n) as usize]);
            for rr in gfx::range_rects(&l, p, n) {
                self.links.push((RectF::new(rr.l + x, rr.t + y, rr.r + x, rr.b + y), u.clone()));
                self.link_names.push(name.clone());
            }
        }
        let h = gfx::layout_metrics(&l).height;
        self.text_items.push((start, text.chars().count(), self.items.len()));
        self.items.push(PItem::Text { x, y, layout: l, default });
        h
    }

    /// Appends a text item's text (and a line break) to the screen reader text; returns where
    /// it starts.
    fn note_text(&mut self, text: &str) -> usize {
        let start = self.chars;
        self.text.push_str(text);
        self.text.push('\n');
        self.chars += text.chars().count() + 1;
        start
    }

    fn plain(&mut self, text: &str, fmt: &IDWriteTextFormat, x: f32, y: f32, w: f32, slot: usize) -> f32 {
        let start = self.note_text(text);
        let Ok(l) = self.dw.layout_str(text, fmt, w, 100_000.0) else { return 0.0 };
        let n = text.encode_utf16().count() as u32;
        gfx::set_effect(self.dw, &l, slot, 0, n);
        let h = gfx::layout_metrics(&l).height;
        self.text_items.push((start, text.chars().count(), self.items.len()));
        self.items.push(PItem::Text { x, y, layout: l, default: self.pal.fg });
        h
    }

    /// Lays out a node at (x, y) with width w; returns the y after it.
    pub(super) fn node(&mut self, n: &Node, x: f32, y: f32, w: f32, depth: usize) -> f32 {
        match &n.block {
            Block::Heading(level, runs) => self.heading(*level, runs, x, y, w),
            Block::Para(runs) => {
                let fmt = self.f.body.clone();
                y + self.runs(runs, &fmt, x, y, w, self.pal.fg) + GAP
            }
            Block::Code { text, .. } => self.code_block(text, x, y, w),
            Block::Quote(inner) => self.quote(inner, x, y, w, depth),
            Block::List { ordered, start, items } => self.list(ordered.then_some(*start), items, x, y, w, depth),
            Block::Rule => {
                self.items.push(PItem::Fill { r: RectF::new(x, y + 6.0, x + w, y + 8.0), fill: Fill::Border });
                y + 14.0 + GAP
            }
            Block::Table { header, align, rows } => self.table(header, align, rows, x, y, w) + GAP,
        }
    }

    /// Headings of levels 1 and 2 get more room above and a rule below.
    fn heading(&mut self, level: u8, runs: &[Run], x: f32, y: f32, w: f32) -> f32 {
        let fmt = self.f.heads[(level as usize).clamp(1, 6) - 1].clone();
        let major = level <= 2;
        let top = y + if major { 8.0 } else { 4.0 };
        let mut bottom = top + self.runs(runs, &fmt, x, top, w, self.pal.fg) + 4.0;
        if major {
            self.items.push(PItem::Fill { r: RectF::new(x, bottom, x + w, bottom + 1.0), fill: Fill::Border });
            bottom += 6.0;
        }
        bottom + GAP * 0.5
    }

    /// Code in the mono font on a background (inserted before the text, to draw under it).
    fn code_block(&mut self, text: &str, x: f32, y: f32, w: f32) -> f32 {
        let fmt = self.f.mono.clone();
        let idx = self.items.len();
        let h = self.plain(if text.is_empty() { " " } else { text }, &fmt, x + 10.0, y + 8.0, w - 20.0, SLOT_FG);
        self.items.insert(idx, PItem::Fill { r: RectF::new(x, y, x + w, y + h + 16.0), fill: Fill::CodeBg });
        y + h + 16.0 + GAP
    }

    /// Indented blocks with a bar on their left.
    fn quote(&mut self, inner: &[Node], x: f32, y: f32, w: f32, depth: usize) -> f32 {
        let bar_idx = self.items.len();
        let mut bottom = y;
        for c in inner {
            bottom = self.node(c, x + 16.0, bottom, w - 16.0, depth + 1);
        }
        let end = (bottom - GAP).max(y + 4.0);
        self.items.insert(bar_idx, PItem::Fill { r: RectF::new(x, y, x + 4.0, end), fill: Fill::QuoteBar });
        end + GAP
    }

    /// The items of a list; `first_number` is None for a bulleted list.
    fn list(&mut self, first_number: Option<u64>, items: &[ListItem], x: f32, y: f32, w: f32, depth: usize) -> f32 {
        let mut bottom = y;
        for (k, item) in items.iter().enumerate() {
            let marker = list_marker(item.task, first_number.map(|n| n + k as u64), depth);
            bottom = self.list_item(&marker, item, x, bottom, w, depth);
        }
        bottom + GAP * 0.6
    }

    /// The marker, then the item's blocks indented beside it (tighter than plain blocks).
    fn list_item(&mut self, marker: &str, item: &ListItem, x: f32, y: f32, w: f32, depth: usize) -> f32 {
        const INDENT: f32 = 26.0;
        let bullet = self.f.bullet.clone();
        self.plain(marker, &bullet, x + 4.0, y, INDENT, SLOT_MUTED);
        // The marker and the item read as one line.
        if self.text.ends_with('\n') {
            self.text.pop();
            self.text.push(' ');
        }
        let mut bottom = y;
        for c in &item.blocks {
            bottom = self.node(c, x + INDENT, bottom, w - INDENT, depth + 1);
        }
        if item.blocks.is_empty() {
            bottom += BODY * 1.4;
        } else {
            bottom -= GAP * 0.6;
        }
        bottom.max(y + BODY)
    }
}

/// Space after a block.
const GAP: f32 = 10.0;

/// A task box, the item's number, or a bullet that alternates with the nesting depth.
fn list_marker(task: Option<bool>, number: Option<u64>, depth: usize) -> String {
    match (task, number) {
        (Some(true), _) => "\u{2611}".to_string(),
        (Some(false), _) => "\u{2610}".to_string(),
        (None, Some(n)) => format!("{n}."),
        (None, None) => if depth.is_multiple_of(2) { "\u{2022}" } else { "\u{25E6}" }.to_string(),
    }
}
