//! The preview pane in the app: showing it, updating and painting it, links, keys and scrolling.

use super::{Builder, Fill, PAD, PItem, PreviewState, make_fonts};
use crate::app::App;
use crate::markdown;
use crate::syntax::Lang;
use crate::ui::gfx::{self, RectF};

impl App {
    pub fn preview_visible(&self) -> bool {
        self.compare.is_none() && !self.ws.docs.is_empty() && self.doc().preview && self.current_lang() == Lang::Markdown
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
        let (id, version) = (self.doc().id, self.doc().editor.version);
        if self.preview_is_current(id, version, width) {
            return;
        }
        if self.preview.fonts.is_none() || self.preview.font_gen != self.look.font_gen {
            self.preview.fonts = Some(make_fonts(&self.dw, &self.settings.font_family, self.look.zoom, self.content_scale()));
        }
        let nodes = markdown::parse(&self.doc().editor.text());
        let fonts = self.preview.fonts.take().expect("preview fonts were just made");
        let mut b = Builder {
            dw: &self.dw,
            f: &fonts,
            items: Vec::new(),
            links: Vec::new(),
            pal: &self.look.pal,
            mono_family: self.settings.font_family.clone(),
            text: String::new(),
            chars: 0,
            text_items: Vec::new(),
            link_names: Vec::new(),
        };
        let (anchors, height) = lay_out_nodes(&mut b, &nodes, width);
        store_layout(&mut self.preview, b, anchors, height);
        let p = &mut self.preview;
        p.fonts = Some(fonts);
        (p.valid, p.doc, p.version, p.width, p.font_gen) = (true, id, version, width, self.look.font_gen);
    }

    /// Whether the preview was laid out for this version of the document, width and fonts.
    fn preview_is_current(&self, id: u64, version: u64, width: f32) -> bool {
        let p = &self.preview;
        p.valid && p.doc == id && p.version == version && (p.width - width).abs() < 0.5 && p.font_gen == self.look.font_gen
    }

    pub fn paint_preview(&mut self, area: RectF) {
        self.update_preview(area.w());
        let max = (self.preview.height - area.h()).max(0.0);
        self.preview.scroll = self.preview.scroll.clamp(0.0, max);
        self.surface.fill(area, self.look.pal.bg);
        self.surface.push_clip(area);
        let off_y = area.t - self.preview.scroll;
        self.paint_preview_items(area, off_y);
        if let Some(i) = self.preview.hover_link
            && let Some((r, _)) = self.preview.links.get(i)
        {
            self.surface.fill(RectF::new(area.l + r.l, r.b + off_y - 1.0, area.l + r.r, r.b + off_y), self.look.pal.link);
        }
        if self.focus == crate::app::Focus::Preview && self.focused {
            self.paint_preview_focus(area, off_y);
        }
        self.surface.pop_clip();
    }

    /// The fills and text items that are on screen (items are at `off_y` from the pane top).
    fn paint_preview_items(&mut self, area: RectF, off_y: f32) {
        let pal = &self.look.pal;
        let s = &mut self.surface;
        for it in &self.preview.items {
            match it {
                PItem::Fill { r, fill } => {
                    if r.b + off_y < area.t || r.t + off_y > area.b {
                        continue;
                    }
                    let c = match fill {
                        Fill::CodeBg | Fill::HeaderBg => pal.code_bg,
                        Fill::QuoteBar => pal.quote_bar,
                        Fill::Border => pal.border,
                    };
                    s.fill(RectF::new(r.l + area.l, r.t + off_y, r.r + area.l, r.b + off_y), c);
                }
                PItem::Text { x, y, layout, default } => {
                    let h = gfx::layout_metrics(layout).height;
                    if y + h + off_y < area.t || y + off_y > area.b {
                        continue;
                    }
                    s.draw_layout(&self.dw, layout, area.l + x, y + off_y, *default, &self.look.slots);
                }
            }
        }
    }

    /// Keyboard focus: a border around the pane, and an outline around the focused link.
    fn paint_preview_focus(&mut self, area: RectF, off_y: f32) {
        let group = self.preview.focus_link.map(|i| self.preview_link_group(i)).unwrap_or_default();
        let rects: Vec<RectF> = group.iter().filter_map(|&i| self.preview.links.get(i)).map(|(r, _)| *r).collect();
        for r in rects {
            let b = RectF::new(area.l + r.l - 2.0, r.t + off_y - 1.0, area.l + r.r + 2.0, r.b + off_y + 1.0);
            crate::app::paint::outline(&mut self.surface, b, 2.0, self.look.pal.accent);
        }
        crate::app::paint::outline(&mut self.surface, area, 2.0, self.look.pal.accent);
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
            VK_ESCAPE => self.focus = crate::app::Focus::Editor,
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
        self.focus = crate::app::Focus::Preview;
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

/// Lays out the document's blocks down the pane. Returns the (source line, y) anchors of the
/// top-level blocks and the height of the whole preview.
fn lay_out_nodes(b: &mut Builder, nodes: &[markdown::Node], width: f32) -> (Vec<(usize, f32)>, f32) {
    let inner = (width - 2.0 * PAD).max(40.0);
    let mut y = PAD;
    let mut anchors = Vec::new();
    for n in nodes {
        anchors.push((n.line, y));
        y = b.node(n, PAD, y, inner, 0);
    }
    (anchors, y + PAD)
}

/// Keeps what the builder laid out; links are new, so hover and focus are checked again.
fn store_layout(p: &mut PreviewState, b: Builder, anchors: Vec<(usize, f32)>, height: f32) {
    p.text = b.text;
    p.text_items = b.text_items;
    p.link_names = b.link_names;
    p.items = b.items;
    p.links = b.links;
    p.anchors = anchors;
    p.height = height;
    p.hover_link = None;
    p.focus_link = p.focus_link.filter(|&i| i < p.links.len());
}
