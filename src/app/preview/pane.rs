//! The preview pane in the app: showing it, updating and painting it, links, keys and scrolling.

use super::{Builder, Fill, PAD, PItem, make_fonts};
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
        let d = self.doc();
        let (id, ver) = (d.id, d.editor.version);
        let p = &self.preview;
        if p.valid && p.doc == id && p.version == ver && (p.width - width).abs() < 0.5 && p.font_gen == self.look.font_gen {
            return;
        }
        if self.preview.fonts.is_none() || self.preview.font_gen != self.look.font_gen {
            self.preview.fonts = Some(make_fonts(&self.dw, &self.settings.font_family, self.look.zoom, self.content_scale()));
        }
        let nodes = markdown::parse(&self.doc().editor.text());
        let fonts = self.preview.fonts.take().unwrap();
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
        p.font_gen = self.look.font_gen;
        p.hover_link = None;
        p.focus_link = p.focus_link.filter(|&i| i < p.links.len());
    }

    pub fn paint_preview(&mut self, area: RectF) {
        self.update_preview(area.w());
        let max = (self.preview.height - area.h()).max(0.0);
        self.preview.scroll = self.preview.scroll.clamp(0.0, max);
        let s = &mut self.surface;
        s.fill(area, self.look.pal.bg);
        s.push_clip(area);
        let off_y = area.t - self.preview.scroll;
        for it in &self.preview.items {
            match it {
                PItem::Fill { r, fill } => {
                    if r.b + off_y < area.t || r.t + off_y > area.b {
                        continue;
                    }
                    let c = match fill {
                        Fill::CodeBg => self.look.pal.code_bg,
                        Fill::QuoteBar => self.look.pal.quote_bar,
                        Fill::Border => self.look.pal.border,
                        Fill::HeaderBg => self.look.pal.code_bg,
                    };
                    s.fill(RectF::new(r.l + area.l, r.t + off_y, r.r + area.l, r.b + off_y), c);
                }
                PItem::Text { x, y, layout, default } => {
                    let m = gfx::layout_metrics(layout);
                    if y + m.height + off_y < area.t || y + off_y > area.b {
                        continue;
                    }
                    s.draw_layout(&self.dw, layout, area.l + x, y + off_y, *default, &self.look.slots);
                }
            }
        }
        if let Some(i) = self.preview.hover_link
            && let Some((r, _)) = self.preview.links.get(i)
        {
            s.fill(RectF::new(area.l + r.l, r.b + off_y - 1.0, area.l + r.r, r.b + off_y), self.look.pal.link);
        }
        // Keyboard focus: a border around the pane, and an outline around the focused link.
        if self.focus == crate::app::Focus::Preview && self.focused {
            let focus_link = self.preview.focus_link.map(|i| self.preview_link_group(i));
            for r in focus_link.unwrap_or_default().iter().filter_map(|&i| self.preview.links.get(i)).map(|(r, _)| *r) {
                let b = RectF::new(area.l + r.l - 2.0, r.t + off_y - 1.0, area.l + r.r + 2.0, r.b + off_y + 1.0);
                crate::app::paint::outline(&mut self.surface, b, 2.0, self.look.pal.accent);
            }
            crate::app::paint::outline(&mut self.surface, area, 2.0, self.look.pal.accent);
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
