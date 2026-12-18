//! Frame painting: tab bar, find bar, editor (gutter, selections, matches, text, carets),
//! scrollbars, Markdown preview, compare view and status bar. All coordinates are DIPs.

mod bars;
mod compare;
mod editor;
mod editor_draw;
mod editor_rows;
mod layout;
mod scrollbars;
mod status;
mod tabs;

use super::{App, Focus};
use crate::ui::gfx::{self, Color, RectF};
use std::collections::HashMap;
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, IDWriteTextLayout};

/// Cache of small UI layouts by (text format, width, text), cleared when fonts change.
#[derive(Default)]
pub struct LayoutCache {
    pub map: HashMap<(usize, u32, String), IDWriteTextLayout>,
    pub gen_: u64,
}

impl LayoutCache {
    /// Entries kept at most; the cache starts over beyond that.
    pub const MAX: usize = 300;

    /// The layout for `key`, made by `make` when missing. Everything cached is dropped when
    /// the fonts changed (`font_gen`) or the cache is full.
    pub fn get_or_make(&mut self, font_gen: u64, key: (usize, u32, String), make: impl FnOnce() -> Option<IDWriteTextLayout>) -> Option<IDWriteTextLayout> {
        if self.gen_ != font_gen || self.map.len() > Self::MAX {
            self.map.clear();
            self.gen_ = font_gen;
        }
        if let Some(l) = self.map.get(&key) {
            return Some(l.clone());
        }
        let l = make()?;
        self.map.insert(key, l.clone());
        Some(l)
    }
}

/// What the editor rows of the last GDI frame showed. A row whose signature is unchanged is
/// still correct in the (persistent) frame bitmap and is not drawn again.
pub struct RowMemo {
    /// Everything that affects every row: geometry, scroll, palette, fonts, settings.
    global: u64,
    /// (row top, signature, fully visible) in frame order.
    rows: Vec<(u32, u64, bool)>,
    /// Bottom of the last row (rows below it show only the background).
    tail: u32,
}

fn hash_of<T: std::hash::Hash>(v: &T) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

pub const TEXT_PAD: f32 = 6.0;
pub const DIVIDER_W: f32 = 5.0;
const HIGHLIGHT_BUDGET: usize = 2 * 1024 * 1024;

impl App {
    /// Renders the whole frame into the surface.
    pub fn render(&mut self) {
        if self.ws.docs.is_empty() {
            return;
        }
        self.prepare_frame();
        if !self.begin_frame() {
            return;
        }
        self.paint_tabs();
        if self.find.bar_height() > 0.0 {
            self.paint_find_bar();
        }
        self.paint_content();
        if let Some(s) = self.geom.status {
            self.paint_status(s);
        }
        self.paint_chrome_focus_ring();
        if self.hover_tip.is_some() {
            self.paint_hover_tip();
        }
        self.paint_d2d_carets();
        let _ = self.surface.end();
        self.frame_dirty = false;
        self.update_a11y();
    }

    /// Loads the active document, lays out the window and brings focus and matches up to date.
    fn prepare_frame(&mut self) {
        let active = self.ws.docs.active();
        self.ensure_loaded(active);
        self.layout_geom();
        self.fix_focus();
        self.refresh_matches();
    }

    /// Starts drawing at the window's size in device pixels. False when the surface failed.
    fn begin_frame(&mut self) -> bool {
        let (w, h) = self.client;
        let (pw, ph) = ((w * self.scale).ceil() as u32, (h * self.scale).ceil() as u32);
        if self.surface.begin(&mut self.dw, self.hwnd, pw, ph, self.scale).is_err() {
            return false;
        }
        self.caret_rects.clear();
        self.uia.begin_frame();
        true
    }

    /// The shortcuts editor, the compare view, or the editor with the preview.
    fn paint_content(&mut self) {
        if self.keys.is_some() {
            self.row_memo = None;
            self.paint_keys();
        } else if self.compare.is_some() {
            self.row_memo = None;
            self.paint_compare();
        } else {
            self.paint_editor();
            if let Some(d) = self.geom.divider {
                self.paint_divider(d);
            }
            if let Some(p) = self.geom.preview {
                self.paint_preview(p);
            }
        }
    }

    /// The divider between editor and preview, in the accent colour while dragged.
    fn paint_divider(&mut self, d: RectF) {
        let line = if self.mouse.dragging_divider { self.look.pal.accent } else { self.look.pal.border };
        self.surface.fill(d, self.look.pal.chrome_bg);
        self.surface.fill(RectF::new(d.l + 2.0, d.t, d.l + 3.0, d.b), line);
    }

    /// Focus ring of a tab, status item, compare button or compare side.
    fn paint_chrome_focus_ring(&mut self) {
        let chrome = matches!(self.focus, Focus::TabStrip(_) | Focus::Status(_) | Focus::CompareRight | Focus::CompareButton(_))
            || (self.focus == Focus::Editor && self.compare.is_some() && self.keys.is_none());
        if chrome
            && self.focused
            && let Some(r) = self.chrome_focus_rect()
        {
            outline(&mut self.surface, r, 2.0, self.look.pal.accent);
        }
    }

    /// Direct2D frames include the carets (GDI draws them as an overlay when presenting).
    fn paint_d2d_carets(&mut self) {
        if !self.surface.is_d2d() || !self.caret.on {
            return;
        }
        for i in 0..self.caret_rects.len() {
            let r = self.caret_rects[i];
            self.surface.fill(r, self.look.pal.caret);
        }
    }

    /// A cached layout for UI text (tab titles, status items, line numbers).
    pub fn cached_layout(&mut self, text: &str, fmt: &IDWriteTextFormat, max_w: f32) -> Option<IDWriteTextLayout> {
        use windows::core::Interface;
        let key = (fmt.as_raw() as usize, max_w.to_bits(), text.to_string());
        let (dw, fonts) = (&self.dw, &self.look.fonts);
        self.lcache.get_or_make(self.look.font_gen, key, || {
            let l = dw.layout_str(text, fmt, max_w.max(1.0), 100.0).ok()?;
            unsafe {
                use windows::Win32::Graphics::DirectWrite::*;
                if max_w < 100_000.0 {
                    let _ = l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, None);
                }
                if fmt.as_raw() == fonts.editor.as_raw() {
                    let _ = l.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, fonts.m.line_h, fonts.m.baseline);
                }
            }
            Some(l)
        })
    }

    pub(super) fn text_at(&mut self, text: &str, fmt: &IDWriteTextFormat, x: f32, y: f32, max_w: f32, color: Color) -> f32 {
        let Some(l) = self.cached_layout(text, fmt, max_w) else { return 0.0 };
        let w = gfx::layout_metrics(&l).widthIncludingTrailingWhitespace;
        self.surface.draw_layout(&self.dw, &l, x, y, color, &self.look.slots);
        w
    }

    pub(super) fn text_width(&mut self, text: &str, fmt: &IDWriteTextFormat) -> f32 {
        self.cached_layout(text, fmt, 100_000.0).map(|l| gfx::layout_metrics(&l).widthIncludingTrailingWhitespace).unwrap_or(0.0)
    }
}

/// Draws a rectangle's border of width `w` (focus rings).
pub(super) fn outline(s: &mut crate::ui::gfx::Surface, r: RectF, w: f32, c: Color) {
    s.fill(RectF::new(r.l, r.t, r.r, r.t + w), c);
    s.fill(RectF::new(r.l, r.b - w, r.r, r.b), c);
    s.fill(RectF::new(r.l, r.t, r.l + w, r.b), c);
    s.fill(RectF::new(r.r - w, r.t, r.r, r.b), c);
}
