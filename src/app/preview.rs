//! Markdown preview pane: lays out parsed blocks with DirectWrite and paints them.

use super::App;
use crate::markdown::{self, Align, Block, Node, Run};
use crate::syntax::{Lang, Tok};
use crate::ui::gfx::{self, Color, Dw, RectF};
use crate::ui::theme::{Palette, SLOT_FG, SLOT_LINK, SLOT_MUTED};
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::HSTRING;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    CodeBg,
    QuoteBar,
    Border,
    HeaderBg,
}

pub enum PItem {
    Text { x: f32, y: f32, layout: IDWriteTextLayout, default: Color },
    Fill { r: RectF, fill: Fill },
}

pub struct PFonts {
    body: IDWriteTextFormat,
    mono: IDWriteTextFormat,
    heads: Vec<IDWriteTextFormat>,
    bullet: IDWriteTextFormat,
}

#[derive(Default)]
pub struct PreviewState {
    pub valid: bool,
    pub doc: u64,
    pub version: u64,
    pub width: f32,
    pub font_gen: u64,
    pub items: Vec<PItem>,
    pub height: f32,
    pub scroll: f32,
    pub links: Vec<(RectF, String)>,
    pub hover_link: Option<usize>,
    /// (source line, y) of top-level blocks, for scroll sync.
    pub anchors: Vec<(usize, f32)>,
    /// Plain text of the preview, for UI Automation.
    pub text: String,
    /// (first character in `text`, characters, index in `items`) of each text item.
    pub text_items: Vec<(usize, usize, usize)>,
    /// The text of each entry of `links`.
    pub link_names: Vec<String>,
    /// The link with keyboard focus (index in `links`).
    pub focus_link: Option<usize>,
    fonts: Option<PFonts>,
}

impl PreviewState {
    pub fn invalidate(&mut self) {
        self.valid = false;
    }

    /// Frees layouts (when the pane is hidden).
    pub fn release(&mut self) {
        self.items.clear();
        self.links.clear();
        self.anchors.clear();
        self.fonts = None;
        self.valid = false;
    }

    /// Preview y for an editor source line (interpolated between block anchors).
    pub fn y_for_line(&self, line: f64) -> f32 {
        let mut prev = (0usize, 0f32);
        for &(l, y) in &self.anchors {
            if l as f64 > line {
                let span = (l - prev.0).max(1) as f64;
                let t = ((line - prev.0 as f64) / span).clamp(0.0, 1.0) as f32;
                return prev.1 + (y - prev.1) * t;
            }
            prev = (l, y);
        }
        prev.1
    }
}

const PAD: f32 = 20.0;
const BODY: f32 = 14.5;

struct Builder<'a> {
    dw: &'a Dw,
    f: &'a PFonts,
    items: Vec<PItem>,
    links: Vec<(RectF, String)>,
    pal: &'a Palette,
    mono_family: String,
    /// The preview's text in reading order, for screen readers.
    text: String,
    /// Characters in `text`.
    chars: usize,
    /// (first character in `text`, characters, item index) of each text item.
    text_items: Vec<(usize, usize, usize)>,
    /// The text of each link rectangle.
    link_names: Vec<String>,
}

impl App {
    pub fn preview_visible(&self) -> bool {
        self.compare.is_none() && !self.docs.is_empty() && self.doc().preview && self.current_lang() == Lang::Markdown
    }

    pub fn toggle_preview(&mut self) {
        let lang = self.current_lang();
        let d = self.doc_mut();
        if !d.preview && lang != Lang::Markdown {
            self.set_status("The preview is available for Markdown documents.");
            return;
        }
        d.preview = !d.preview;
        if !d.preview {
            self.preview.release();
        }
        self.preview.invalidate();
        self.schedule_checkpoint();
        self.invalidate();
    }

    /// Rebuilds the preview layout if the document, width or fonts changed.
    pub fn update_preview(&mut self, width: f32) {
        let d = self.doc();
        let (id, ver) = (d.id, d.editor.version);
        let p = &self.preview;
        if p.valid && p.doc == id && p.version == ver && (p.width - width).abs() < 0.5 && p.font_gen == self.font_gen {
            return;
        }
        if self.preview.fonts.is_none() || self.preview.font_gen != self.font_gen {
            self.preview.fonts = Some(make_fonts(&self.dw, &self.settings.font_family, self.zoom, self.content_scale()));
        }
        let nodes = markdown::parse(&self.doc().editor.text());
        let fonts = self.preview.fonts.take().unwrap();
        let mut b = Builder {
            dw: &self.dw,
            f: &fonts,
            items: Vec::new(),
            links: Vec::new(),
            pal: &self.pal,
            mono_family: self.settings.font_family.clone(),
            text: String::new(),
            chars: 0,
            text_items: Vec::new(),
            link_names: Vec::new(),
        };
        let inner = (width - 2.0 * PAD).max(40.0);
        let mut y = PAD;
        let mut anchors = Vec::new();
        for n in &nodes {
            anchors.push((n.line, y));
            y = b.node(n, PAD, y, inner, 0);
        }
        let (items, links, text, text_items, link_names) = (b.items, b.links, b.text, b.text_items, b.link_names);
        let p = &mut self.preview;
        p.text = text;
        p.text_items = text_items;
        p.link_names = link_names;
        p.fonts = Some(fonts);
        p.items = items;
        p.links = links;
        p.anchors = anchors;
        p.height = y + PAD;
        p.valid = true;
        p.doc = id;
        p.version = ver;
        p.width = width;
        p.font_gen = self.font_gen;
        p.hover_link = None;
        p.focus_link = p.focus_link.filter(|&i| i < p.links.len());
    }

    pub fn paint_preview(&mut self, area: RectF) {
        self.update_preview(area.w());
        let max = (self.preview.height - area.h()).max(0.0);
        self.preview.scroll = self.preview.scroll.clamp(0.0, max);
        let s = &mut self.surface;
        s.fill(area, self.pal.bg);
        s.push_clip(area);
        let off_y = area.t - self.preview.scroll;
        for it in &self.preview.items {
            match it {
                PItem::Fill { r, fill } => {
                    if r.b + off_y < area.t || r.t + off_y > area.b {
                        continue;
                    }
                    let c = match fill {
                        Fill::CodeBg => self.pal.code_bg,
                        Fill::QuoteBar => self.pal.quote_bar,
                        Fill::Border => self.pal.border,
                        Fill::HeaderBg => self.pal.code_bg,
                    };
                    s.fill(RectF::new(r.l + area.l, r.t + off_y, r.r + area.l, r.b + off_y), c);
                }
                PItem::Text { x, y, layout, default } => {
                    let m = gfx::layout_metrics(layout);
                    if y + m.height + off_y < area.t || y + off_y > area.b {
                        continue;
                    }
                    s.draw_layout(&self.dw, layout, area.l + x, y + off_y, *default, &self.slots);
                }
            }
        }
        if let Some(i) = self.preview.hover_link
            && let Some((r, _)) = self.preview.links.get(i)
        {
            s.fill(RectF::new(area.l + r.l, r.b + off_y - 1.0, area.l + r.r, r.b + off_y), self.pal.link);
        }
        // Keyboard focus: a border around the pane, and an outline around the focused link.
        if self.focus == super::Focus::Preview && self.focused {
            let focus_link = self.preview.focus_link.map(|i| self.preview_link_group(i));
            for r in focus_link.unwrap_or_default().iter().filter_map(|&i| self.preview.links.get(i)).map(|(r, _)| *r) {
                let b = RectF::new(area.l + r.l - 2.0, r.t + off_y - 1.0, area.l + r.r + 2.0, r.b + off_y + 1.0);
                super::paint::outline(&mut self.surface, b, 2.0, self.pal.accent);
            }
            super::paint::outline(&mut self.surface, area, 2.0, self.pal.accent);
        }
        self.surface.pop_clip();
    }

    /// The rectangles (indexes in `links`) of the link that rectangle `i` belongs to: a link
    /// that wraps has one rectangle per line.
    pub fn preview_link_group(&self, i: usize) -> Vec<usize> {
        let p = &self.preview;
        let same = |a: usize, b: usize| p.links[a].1 == p.links[b].1 && p.link_names.get(a) == p.link_names.get(b);
        let mut first = i;
        while first > 0 && same(first - 1, first) && p.links[first - 1].0.t < p.links[first].0.t {
            first -= 1;
        }
        let mut v = vec![first];
        while let Some(&last) = v.last() {
            if last + 1 < p.links.len() && same(last, last + 1) && p.links[last + 1].0.t > p.links[last].0.t {
                v.push(last + 1);
            } else {
                break;
            }
        }
        v
    }

    /// First rectangle of every link, in reading order.
    pub fn preview_link_starts(&self) -> Vec<usize> {
        let mut v = Vec::new();
        let mut i = 0;
        while i < self.preview.links.len() {
            v.push(i);
            i += self.preview_link_group(i).len().max(1);
        }
        v
    }

    /// Opens link `i` like a click: web and mail links in the browser, relative links to
    /// files next to the document.
    pub fn open_preview_link(&mut self, i: usize) {
        let Some((_, url)) = self.preview.links.get(i) else { return };
        let url = url.clone();
        if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
            crate::platform::shell_open(&url);
        } else if !url.starts_with('#')
            && let Some(dir) = self.doc().path.as_ref().and_then(|p| p.parent())
        {
            // A relative link: the file next to the document.
            let target = dir.join(url.split('#').next().unwrap_or(""));
            if target.is_file() {
                self.open_path(&target, None);
            }
        }
    }

    /// Keys while the preview has focus (F6): scrolling, Tab between links, Enter to open one,
    /// Esc back to the editor. Returns true when handled.
    pub fn preview_key(&mut self, vk: u16, ctrl: bool, shift: bool, alt: bool) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        if alt {
            return false;
        }
        let Some(area) = self.geom.preview else { return false };
        let page = (area.h() * 0.9).max(20.0);
        let step = 40.0;
        match VIRTUAL_KEY(vk) {
            VK_UP if !ctrl => self.preview.scroll -= step,
            VK_DOWN if !ctrl => self.preview.scroll += step,
            VK_PRIOR => self.preview.scroll -= page,
            VK_NEXT => self.preview.scroll += page,
            VK_HOME if ctrl => self.preview.scroll = 0.0,
            VK_END if ctrl => self.preview.scroll = self.preview.height,
            VK_TAB if !ctrl => {
                let starts = self.preview_link_starts();
                if starts.is_empty() {
                    return true;
                }
                let cur = self.preview.focus_link.map(|i| self.preview_link_group(i)[0]);
                let pos = cur.and_then(|c| starts.iter().position(|&s| s == c));
                let next = match (pos, shift) {
                    (None, false) => 0,
                    (None, true) => starts.len() - 1,
                    (Some(p), false) => (p + 1) % starts.len(),
                    (Some(p), true) => (p + starts.len() - 1) % starts.len(),
                };
                self.preview_focus_link(starts[next]);
            }
            VK_RETURN => {
                if let Some(i) = self.preview.focus_link {
                    self.open_preview_link(i);
                }
            }
            VK_ESCAPE => self.focus = super::Focus::Editor,
            _ => return false,
        }
        let max = (self.preview.height - area.h()).max(0.0);
        self.preview.scroll = self.preview.scroll.clamp(0.0, max);
        self.invalidate();
        true
    }

    /// Scrolls the preview so that character `pos` of its text (as read by screen readers) is
    /// on screen.
    pub fn preview_scroll_to(&mut self, pos: usize) {
        let Some(area) = self.geom.preview else { return };
        let p = &self.preview;
        let item = p.text_items.iter().rev().find(|&&(start, _, _)| start <= pos).map(|&(_, _, i)| i);
        let Some(PItem::Text { y, layout, .. }) = item.and_then(|i| p.items.get(i)) else { return };
        let h = gfx::layout_metrics(layout).height;
        if *y < p.scroll || y + h > p.scroll + area.h() {
            let max = (p.height - area.h()).max(0.0);
            self.preview.scroll = (y - area.h() / 3.0).clamp(0.0, max);
            self.invalidate();
        }
    }

    /// Gives link `i` keyboard focus and scrolls it into view.
    pub fn preview_focus_link(&mut self, i: usize) {
        let Some(area) = self.geom.preview else { return };
        let Some((r, _)) = self.preview.links.get(i) else { return };
        self.focus = super::Focus::Preview;
        self.preview.focus_link = Some(i);
        if r.t < self.preview.scroll || r.b > self.preview.scroll + area.h() {
            self.preview.scroll = (r.t - area.h() / 3.0).max(0.0);
        }
        self.invalidate();
    }

    /// Link under a point in the preview pane (pane-relative coordinates).
    pub fn preview_link_at(&self, x: f32, y: f32) -> Option<usize> {
        let y = y + self.preview.scroll;
        self.preview.links.iter().position(|(r, _)| r.contains(x, y))
    }

    /// Keeps the preview roughly in step with the editor.
    pub fn sync_preview_scroll(&mut self) {
        if !self.preview_visible() || !self.preview.valid {
            return;
        }
        let line = self.doc().view.scroll_line;
        self.preview.scroll = (self.preview.y_for_line(line) - PAD).max(0.0);
    }
}

fn make_fonts(dw: &Dw, mono: &str, zoom: f32, scale: f32) -> PFonts {
    let z = (1.0 + zoom / 11.0) * scale;
    let f = |fam: &str, size: f32, bold: bool| {
        let fmt = dw.text_format(fam, "Segoe UI", size * z, bold, false).expect("format");
        unsafe {
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
        }
        fmt
    };
    PFonts {
        body: f("Segoe UI", BODY, false),
        mono: f(mono, BODY - 1.5, false),
        heads: [28.0, 23.0, 19.0, 16.5, BODY, 13.0].iter().map(|&s| f("Segoe UI", s, true)).collect(),
        bullet: f("Segoe UI", BODY, false),
    }
}

impl Builder<'_> {
    /// Lays out runs; returns the layout and its height.
    fn runs(&mut self, runs: &[Run], fmt: &IDWriteTextFormat, x: f32, y: f32, w: f32, default: Color) -> f32 {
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
    fn node(&mut self, n: &Node, x: f32, y: f32, w: f32, depth: usize) -> f32 {
        let fg = self.pal.fg;
        let gap = 10.0;
        match &n.block {
            Block::Heading(level, runs) => {
                let fmt = self.f.heads[(*level as usize).clamp(1, 6) - 1].clone();
                let top = y + if *level <= 2 { 8.0 } else { 4.0 };
                let h = self.runs(runs, &fmt, x, top, w, fg);
                let mut y2 = top + h + 4.0;
                if *level <= 2 {
                    self.items.push(PItem::Fill { r: RectF::new(x, y2, x + w, y2 + 1.0), fill: Fill::Border });
                    y2 += 6.0;
                }
                y2 + gap * 0.5
            }
            Block::Para(runs) => {
                let fmt = self.f.body.clone();
                y + self.runs(runs, &fmt, x, y, w, fg) + gap
            }
            Block::Code { text, .. } => {
                let fmt = self.f.mono.clone();
                let idx = self.items.len();
                let h = self.plain(if text.is_empty() { " " } else { text }, &fmt, x + 10.0, y + 8.0, w - 20.0, SLOT_FG);
                self.items.insert(idx, PItem::Fill { r: RectF::new(x, y, x + w, y + h + 16.0), fill: Fill::CodeBg });
                y + h + 16.0 + gap
            }
            Block::Quote(inner) => {
                let mut y2 = y;
                let bar_idx = self.items.len();
                for c in inner {
                    y2 = self.node(c, x + 16.0, y2, w - 16.0, depth + 1);
                }
                let end = (y2 - gap).max(y + 4.0);
                self.items.insert(bar_idx, PItem::Fill { r: RectF::new(x, y, x + 4.0, end), fill: Fill::QuoteBar });
                end + gap
            }
            Block::List { ordered, start, items } => {
                let mut y2 = y;
                let indent = 26.0;
                for (k, it) in items.iter().enumerate() {
                    let marker = match (it.task, ordered) {
                        (Some(true), _) => "\u{2611}".to_string(),
                        (Some(false), _) => "\u{2610}".to_string(),
                        (None, true) => format!("{}.", start + k as u64),
                        (None, false) => if depth.is_multiple_of(2) { "\u{2022}" } else { "\u{25E6}" }.to_string(),
                    };
                    let bf = self.f.bullet.clone();
                    self.plain(&marker, &bf, x + 4.0, y2, indent, SLOT_MUTED);
                    // The marker and the item read as one line.
                    if self.text.ends_with('\n') {
                        self.text.pop();
                        self.text.push(' ');
                    }
                    let mut y3 = y2;
                    for (bi, c) in it.blocks.iter().enumerate() {
                        y3 = self.node(c, x + indent, y3, w - indent, depth + 1);
                        if bi + 1 == it.blocks.len() {
                            y3 -= gap * 0.6; // tighter list items
                        }
                    }
                    if it.blocks.is_empty() {
                        y3 += BODY * 1.4;
                    }
                    y2 = y3.max(y2 + BODY);
                }
                y2 + gap * 0.6
            }
            Block::Rule => {
                self.items.push(PItem::Fill { r: RectF::new(x, y + 6.0, x + w, y + 8.0), fill: Fill::Border });
                y + 14.0 + gap
            }
            Block::Table { header, align, rows } => self.table(header, align, rows, x, y, w) + gap,
        }
    }

    fn table(&mut self, header: &[Vec<Run>], align: &[Align], rows: &[Vec<Vec<Run>>], x: f32, y: f32, w: f32) -> f32 {
        let cols = align.len().max(1);
        let pad = 8.0;
        // Per column: the natural width (all on one line) and the minimum width (longest word).
        let mut nat = vec![30.0f32; cols];
        let mut min = vec![30.0f32; cols];
        let mono = self.mono_family.clone();
        let measure = |dw: &Dw, runs: &[Run], fmt: &IDWriteTextFormat| -> (f32, f32) {
            // Same text and fonts as `runs` draws, so code spans are measured in the mono font.
            let t: String = runs.iter().map(|r| r.text.as_str()).collect();
            let Ok(l) = dw.layout_str(&t, fmt, 100_000.0, 1000.0) else { return (0.0, 0.0) };
            style_fonts(&l, runs, &mono);
            let max = gfx::layout_metrics(&l).widthIncludingTrailingWhitespace;
            let min = unsafe { l.DetermineMinWidth() }.unwrap_or(max);
            (min.min(max), max)
        };
        let hfmt = self.f.heads[4].clone();
        let bfmt = self.f.body.clone();
        let cells = header.iter().map(|c| (c, &hfmt)).enumerate().take(cols).chain(rows.iter().flat_map(|r| r.iter().map(|c| (c, &bfmt)).enumerate().take(cols)));
        for (c, (cell, fmt)) in cells {
            let (lo, hi) = measure(self.dw, cell, fmt);
            min[c] = min[c].max(lo + 2.0 * pad);
            nat[c] = nat[c].max(hi + 2.0 * pad);
        }
        let widths = column_widths(&min, &nat, w);
        let table_w: f32 = widths.iter().sum();
        let mut yy = y;
        let all: Vec<(&[Vec<Run>], bool)> = std::iter::once((header, true)).chain(rows.iter().map(|r| (r.as_slice(), false))).collect();
        for (cells, is_head) in all {
            let start = self.items.len();
            let mut xx = x;
            let mut row_h: f32 = 0.0;
            for (c, &width) in widths.iter().enumerate().take(cols) {
                let runs: &[Run] = cells.get(c).map(|v| v.as_slice()).unwrap_or(&[]);
                let fmt = if is_head { hfmt.clone() } else { bfmt.clone() };
                let cw = width - 2.0 * pad;
                let idx = self.items.len();
                let h = self.runs(runs, &fmt, xx + pad, yy + pad * 0.6, cw.max(4.0), self.pal.fg);
                // Alignment: shift the layout.
                if let Some(PItem::Text { layout, .. }) = self.items.get(idx) {
                    unsafe {
                        let _ = layout.SetTextAlignment(match align.get(c) {
                            Some(Align::Center) => DWRITE_TEXT_ALIGNMENT_CENTER,
                            Some(Align::Right) => DWRITE_TEXT_ALIGNMENT_TRAILING,
                            _ => DWRITE_TEXT_ALIGNMENT_LEADING,
                        });
                    }
                }
                row_h = row_h.max(h + pad * 1.2);
                xx += width;
            }
            if is_head {
                self.items.insert(start, PItem::Fill { r: RectF::new(x, yy, x + table_w, yy + row_h), fill: Fill::HeaderBg });
            }
            // Grid lines.
            self.items.push(PItem::Fill { r: RectF::new(x, yy, x + table_w, yy + 1.0), fill: Fill::Border });
            let mut gx = x;
            for wcol in &widths {
                self.items.push(PItem::Fill { r: RectF::new(gx, yy, gx + 1.0, yy + row_h), fill: Fill::Border });
                gx += wcol;
            }
            self.items.push(PItem::Fill { r: RectF::new(gx - 1.0, yy, gx, yy + row_h), fill: Fill::Border });
            yy += row_h;
        }
        self.items.push(PItem::Fill { r: RectF::new(x, yy, x + table_w, yy + 1.0), fill: Fill::Border });
        yy + 1.0
    }
}

/// Sets the fonts of a layout of the runs' text: bold, italic, and the mono family for code.
fn style_fonts(l: &IDWriteTextLayout, runs: &[Run], mono_family: &str) {
    let mono = HSTRING::from(mono_family);
    let mut pos = 0u32;
    for r in runs {
        let len = r.text.encode_utf16().count() as u32;
        let range = DWRITE_TEXT_RANGE { startPosition: pos, length: len };
        unsafe {
            if r.bold {
                let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
            }
            if r.italic {
                let _ = l.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range);
            }
            if r.code {
                let _ = l.SetFontFamilyName(&mono, range);
            }
        }
        pos += len;
    }
}

/// Column widths for a table of width at most `w`, as browsers lay out an automatic table:
/// natural widths if they fit; otherwise each column keeps its minimum (longest word) and the
/// space left is shared in proportion to how much wider each column would like to be. If even
/// the minimums do not fit, they are scaled down.
fn column_widths(min: &[f32], nat: &[f32], w: f32) -> Vec<f32> {
    let total_nat: f32 = nat.iter().sum();
    if total_nat <= w {
        return nat.to_vec();
    }
    let total_min: f32 = min.iter().sum();
    if total_min >= w {
        return min.iter().map(|m| (m * w / total_min).max(24.0)).collect();
    }
    let extra = w - total_min;
    let want = total_nat - total_min;
    min.iter().zip(nat).map(|(m, n)| m + (n - m) * extra / want).collect()
}

#[cfg(test)]
mod column_tests {
    use super::column_widths;

    #[test]
    fn natural_widths_when_they_fit() {
        assert_eq!(column_widths(&[20.0, 20.0], &[50.0, 60.0], 200.0), vec![50.0, 60.0]);
    }

    #[test]
    fn short_columns_keep_their_width_next_to_a_long_one() {
        // Two short columns and one long paragraph column.
        let w = column_widths(&[90.0, 60.0, 100.0], &[120.0, 70.0, 3000.0], 800.0);
        assert!(w[0] >= 90.0 && w[1] >= 60.0, "{w:?}");
        assert!((w.iter().sum::<f32>() - 800.0).abs() < 0.01);
    }

    #[test]
    fn minimums_scaled_when_too_wide() {
        let w = column_widths(&[300.0, 300.0], &[600.0, 600.0], 300.0);
        assert!((w[0] - 150.0).abs() < 0.01 && (w[1] - 150.0).abs() < 0.01);
    }
}
