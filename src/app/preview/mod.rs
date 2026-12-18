//! Markdown preview pane: lays out parsed blocks with DirectWrite and paints them.

mod blocks;
mod pane;
mod table;

pub use table::column_widths;

use crate::ui::gfx::{Color, Dw, RectF};
use crate::ui::theme::Palette;
use windows::Win32::Graphics::DirectWrite::*;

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
