//! Exact text positions, answered on the UI thread from the DirectWrite layouts that were
//! painted.

use super::{COMPARE_LEFT, COMPARE_RIGHT, EDITOR, PREVIEW, clip, colorref, utf16_offsets};
use crate::a11y;
use crate::app::App;
use crate::app::paint::TEXT_PAD;
use crate::ui::gfx::{self, RectF};

impl App {
    pub fn a11y_query(&mut self, q: &a11y::Query) -> Option<a11y::Answer> {
        use a11y::{Answer, Query};
        match *q {
            Query::Rects(EDITOR, a, b) if self.keys.is_none() && self.compare.is_none() => Some(Answer::Rects(self.editor_rects(a, b))),
            Query::Point(EDITOR, x, y) if self.keys.is_none() && self.compare.is_none() => Some(Answer::Pos(self.pos_at_point(x, y))),
            Query::Rects(PREVIEW, a, b) if self.geom.preview.is_some() => Some(Answer::Rects(self.preview_rects(a, b))),
            Query::Runs(EDITOR, a, b) if self.keys.is_none() && self.compare.is_none() => self.editor_runs(a, b).map(Answer::Runs),
            Query::Point(id @ (COMPARE_LEFT | COMPARE_RIGHT), x, y) if self.compare.is_some() => self.compare_pos(id == COMPARE_RIGHT, x, y).map(Answer::Pos),
            Query::Point(PREVIEW, x, y) => self.preview_pos(x, y).map(Answer::Pos),
            Query::Rects(id @ (COMPARE_LEFT | COMPARE_RIGHT), a, b) if self.compare.is_some() => Some(Answer::Rects(self.compare_rects(id == COMPARE_RIGHT, a, b))),
            _ => None,
        }
    }

    /// Rectangles of characters `a..b` of the editor, one per row of each line on screen.
    fn editor_rects(&self, a: usize, b: usize) -> Vec<RectF> {
        let g = self.geom.text;
        let m = self.look.fonts.m;
        let sx = if self.wrap_on() { 0.0 } else { self.doc().view.scroll_x };
        let wrap_cols = crate::ui::editor_view::long_cols(self.wrap_width(), &m);
        let x0 = g.l + TEXT_PAD - sx;
        let mut out = Vec::new();
        for p in &self.view.placed {
            let e = &p.entry;
            let (ls, le) = (p.start_char, p.start_char + e.chars);
            // The range touches this line (its line break included).
            if b < ls || a > le || (b == ls && a < b) {
                continue;
            }
            let (s, t) = (a.max(ls) - ls, b.min(le) - ls);
            let top = g.t + p.y;
            let mut rects = Vec::new();
            match (&e.layout, e.long) {
                (Some(l), false) => {
                    let (u0, u1) = (e.to_u16(s), e.to_u16(t));
                    if u1 > u0 {
                        rects.extend(gfx::range_rects(l, u0, u1 - u0).into_iter().map(|r| RectF::new(x0 + r.l, top + r.t, x0 + r.r, top + r.b)));
                    }
                }
                _ if t > s => {
                    // Long lines are drawn on the monospace grid.
                    let c = wrap_cols.unwrap_or(usize::MAX);
                    let mut k = s;
                    while k < t {
                        let row = k / c.max(1);
                        let end = t.min((row + 1).saturating_mul(c));
                        let (xa, xb) = ((k - row * c) as f32 * m.char_w, (end - row * c) as f32 * m.char_w);
                        let y = top + row as f32 * m.line_h;
                        rects.push(RectF::new(x0 + xa, y, x0 + xb, y + m.line_h));
                        k = end;
                    }
                }
                _ => {}
            }
            if rects.is_empty() {
                // Empty range or line break only: a thin rectangle at the position.
                let (x, y, h) = crate::ui::editor_view::entry_caret(e, s, &m, wrap_cols, top);
                rects.push(RectF::new(x0 + x, y, x0 + x + 1.0, y + h));
            }
            out.extend(rects.into_iter().filter_map(|r| clip(r, g)));
        }
        out
    }

    /// Syntax colour runs of the editor's characters `a..b` (at most 2000 lines are coloured;
    /// the rest of a longer range is reported in the default colour). `None` while the
    /// highlighter has not reached the range yet.
    fn editor_runs(&mut self, a: usize, b: usize) -> Option<Vec<(usize, usize, u32)>> {
        let fg = colorref(self.look.pal.fg);
        let id = self.doc().id;
        let rope = self.doc().editor.rope.clone();
        let (a, b) = (a.min(rope.len_chars()), b.min(rope.len_chars()));
        let mut colours: Vec<u32> = Vec::new();
        let la = rope.char_to_line(a);
        let lb = rope.char_to_line(b).min(la + 2000);
        let hl = if self.settings.syntax_highlighting { self.ws.hl.get_mut(&id) } else { None };
        if let Some(h) = hl.filter(|h| h.lang != crate::syntax::Lang::Plain) {
            if !h.catch_up(&rope, la, 2 * 1024 * 1024) {
                return None;
            }
            let st = h.state_at(&rope, la)?;
            let lines: Vec<String> = (la..=lb).map(|i| rope.line(i).to_string().trim_end_matches(['\r', '\n']).to_string()).collect();
            let refs: Vec<&str> = lines.iter().map(|x| x.as_str()).collect();
            let spans = h.highlight_lines(&refs, st);
            for (i, line) in lines.iter().enumerate() {
                let mut per = vec![fg; line.chars().count()];
                let byte_to_char = |bpos: u32| line[..(bpos as usize).min(line.len())].chars().count();
                for sp in spans.get(i).map(|v| v.as_slice()).unwrap_or_default() {
                    if sp.tok == crate::syntax::Tok::Normal {
                        continue;
                    }
                    let c = colorref(self.look.pal.tokens[sp.tok as usize]);
                    for x in per.iter_mut().take(byte_to_char(sp.end)).skip(byte_to_char(sp.start)) {
                        *x = c;
                    }
                }
                let n = per.len();
                colours.extend(per);
                // The line break.
                colours.extend(std::iter::repeat_n(fg, rope.line(la + i).len_chars() - n));
            }
        }
        // Runs over a..b, characters past the coloured lines in the default colour.
        let base = rope.line_to_char(la);
        let colour_at = |p: usize| colours.get(p - base).copied().unwrap_or(fg);
        let mut runs: Vec<(usize, usize, u32)> = Vec::new();
        for p in a..b {
            let c = colour_at(p);
            match runs.last_mut() {
                Some(r) if r.2 == c && r.1 == p => r.1 = p + 1,
                _ => runs.push((p, p + 1, c)),
            }
            if p - a > 1_000_000 {
                // Very large ranges: the rest in one run of the default colour.
                runs.push((p + 1, b, fg));
                break;
            }
        }
        Some(runs)
    }

    /// The character of a compare side at a client point (rows on screen).
    fn compare_pos(&self, right: bool, x: f32, y: f32) -> Option<usize> {
        let c = self.compare.as_ref()?;
        let m = self.look.fonts.m;
        let (rope, lines, pane) = if right { (&c.right_rope, &c.right_lines, c.panes[1]) } else { (&c.left_rope, &c.left_lines, c.panes[0]) };
        let x0 = pane.l + c.gutter_w - c.scroll_x;
        // The nearest row with a line of this side.
        let rows: Vec<(usize, f32)> = c.shown.iter().filter_map(|&(ri, ty)| c.rows.get(ri).and_then(|r| if right { r.r } else { r.l }).map(|li| (li, ty))).collect();
        let &(li, _) = rows.iter().find(|&&(_, ty)| y < ty + m.line_h).or(rows.last())?;
        let text = lines.get(li)?;
        let expanded: String = text.chars().map(|ch| if ch == '\t' { " ".repeat(self.settings.tab_width) } else { ch.to_string() }).collect();
        let l = self.dw.layout_str(&expanded, &self.look.fonts.editor, 100_000.0, 100.0).ok()?;
        let (u, _) = gfx::hit_point(&l, x - x0, m.line_h / 2.0);
        let mut acc = 0u32;
        let mut col = text.chars().count();
        for (k, ch) in text.chars().enumerate() {
            if acc >= u {
                col = k;
                break;
            }
            acc += if ch == '\t' { self.settings.tab_width as u32 } else { ch.len_utf16() as u32 };
        }
        Some(rope.line_to_char(li) + col)
    }

    /// Text items of the preview that hold characters `a..b`, with the layout's position.
    fn preview_rects(&self, a: usize, b: usize) -> Vec<RectF> {
        let Some(area) = self.geom.preview else { return Vec::new() };
        let p = &self.preview;
        let mut out = Vec::new();
        for &(start, n, item) in &p.text_items {
            if b < start || a > start + n || (b == start && a < start) {
                continue;
            }
            let Some(crate::app::preview::PItem::Text { x, y, layout, .. }) = p.items.get(item) else { continue };
            let units: Vec<u32> = utf16_offsets(p.text.chars().skip(start).take(n));
            let (s, t) = (a.max(start) - start, b.min(start + n) - start);
            let (ox, oy) = (area.l + x, area.t - p.scroll + y);
            let rects = if t > s {
                gfx::range_rects(layout, units[s], units[t] - units[s])
            } else {
                let (cx, cy, h) = gfx::hit_position(layout, units[s], false);
                vec![RectF::new(cx, cy, cx + 1.0, cy + h)]
            };
            out.extend(rects.into_iter().filter_map(|r| clip(RectF::new(ox + r.l, oy + r.t, ox + r.r, oy + r.b), area)));
        }
        out
    }

    /// The preview character at a client point.
    fn preview_pos(&self, x: f32, y: f32) -> Option<usize> {
        let area = self.geom.preview?;
        let p = &self.preview;
        let mut best = None;
        for &(start, n, item) in &p.text_items {
            let Some(crate::app::preview::PItem::Text { x: lx, y: ly, layout, .. }) = p.items.get(item) else { continue };
            let (ox, oy) = (area.l + lx, area.t - p.scroll + ly);
            let h = gfx::layout_metrics(layout).height;
            if y < oy {
                break;
            }
            let (u, _) = gfx::hit_point(layout, x - ox, (y - oy).min(h - 1.0));
            let units = utf16_offsets(p.text.chars().skip(start).take(n));
            best = Some(start + units.iter().position(|&v| v >= u).unwrap_or(n));
            if y < oy + h {
                break;
            }
        }
        best
    }

    /// Rectangles of characters `a..b` of one side of the comparison (rows on screen).
    fn compare_rects(&self, right: bool, a: usize, b: usize) -> Vec<RectF> {
        let Some(c) = &self.compare else { return Vec::new() };
        let m = self.look.fonts.m;
        let (rope, lines, pane) = if right { (&c.right_rope, &c.right_lines, c.panes[1]) } else { (&c.left_rope, &c.left_lines, c.panes[0]) };
        let area = RectF::new(pane.l + c.gutter_w, pane.t, pane.r, pane.b);
        let x0 = pane.l + c.gutter_w - c.scroll_x;
        let mut out = Vec::new();
        for &(ri, y) in &c.shown {
            let Some(li) = c.rows.get(ri).and_then(|r| if right { r.r } else { r.l }) else { continue };
            let Some(text) = lines.get(li) else { continue };
            let ls = rope.line_to_char(li);
            let n = text.chars().count();
            if b < ls || a > ls + n || (b == ls && a < ls) {
                continue;
            }
            let (s, t) = (a.max(ls) - ls, b.min(ls + n) - ls);
            let expanded: String = text.chars().map(|ch| if ch == '\t' { " ".repeat(self.settings.tab_width) } else { ch.to_string() }).collect();
            // Character k of the line starts at this UTF-16 offset of the expanded text.
            let mut units = vec![0u32];
            for ch in text.chars() {
                let w = if ch == '\t' { self.settings.tab_width as u32 } else { ch.len_utf16() as u32 };
                units.push(units.last().unwrap() + w);
            }
            let Ok(l) = self.dw.layout_str(&expanded, &self.look.fonts.editor, 100_000.0, 100.0) else { continue };
            let rects = if t > s {
                gfx::range_rects(&l, units[s], units[t] - units[s])
            } else {
                let (cx, _, _) = gfx::hit_position(&l, units[s], false);
                vec![RectF::new(cx, 0.0, cx + 1.0, m.line_h)]
            };
            out.extend(rects.into_iter().filter_map(|r| clip(RectF::new(x0 + r.l, y, x0 + r.r, y + m.line_h), area)));
        }
        out
    }
}
