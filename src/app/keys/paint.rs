//! Painting the shortcuts editor: header with the filter, column titles, the command rows,
//! the scroll position and the footer.

use super::{COLS_H, FOOTER_H, HEADER_H, KeysHit, KeysPanel, ROW_H};
use crate::app::App;
use crate::shortcuts::{Command, KeyChord};
use crate::ui::gfx::{Color, RectF};

type Hits = Vec<(RectF, KeysHit)>;

/// Where the parts of the panel go. Sizes follow the Windows "Text size" setting.
struct PanelLayout {
    area: RectF,
    line_h: f32,
    header_h: f32,
    cols_h: f32,
    row_h: f32,
    footer_h: f32,
    label_x: f32,
    id_x: f32,
    key_x: f32,
}

impl PanelLayout {
    fn header(&self) -> RectF {
        RectF::new(self.area.l, self.area.t, self.area.r, self.area.t + self.header_h)
    }

    fn column_titles(&self) -> RectF {
        let top = self.header().b;
        RectF::new(self.area.l, top, self.area.r, top + self.cols_h)
    }

    fn body(&self) -> RectF {
        RectF::new(self.area.l, self.column_titles().b, self.area.r, self.area.b - self.footer_h)
    }

    fn footer(&self) -> RectF {
        RectF::new(self.area.l, self.area.b - self.footer_h, self.area.r, self.area.b)
    }

    fn rows_fitting(&self) -> usize {
        (self.body().h() / self.row_h).floor().max(1.0) as usize
    }

    fn row(&self, k: usize) -> RectF {
        let top = self.body().t;
        RectF::new(self.area.l, top + k as f32 * self.row_h, self.area.r, top + (k + 1) as f32 * self.row_h)
    }

    /// Top of a line of text centred in a band of height `band_h` starting at `top`.
    fn text_top(&self, top: f32, band_h: f32) -> f32 {
        top + (band_h - self.line_h) / 2.0
    }
}

impl App {
    pub(in crate::app) fn paint_keys(&mut self) {
        let mut panel = self.keys.take().expect("shortcuts panel is open");
        let list = panel.visible(&self.keymap);
        let layout = self.keys_layout();
        let rows = layout.rows_fitting();
        panel.scroll = panel.scroll.min(list.len().saturating_sub(rows));
        self.surface.fill(layout.area, self.look.pal.bg);
        let mut hits = self.paint_keys_header(&panel, &layout, list.len());
        self.paint_keys_column_titles(&layout);
        hits.extend(self.paint_keys_rows(&panel, &list, &layout));
        self.paint_keys_scroll_thumb(&panel, list.len(), &layout);
        self.paint_keys_footer(&panel, &layout);
        panel.hits = hits;
        self.keys = Some(panel);
    }

    fn keys_layout(&self) -> PanelLayout {
        let area = self.geom.content;
        let u = self.ui_scale();
        let w = area.w();
        PanelLayout {
            area,
            line_h: self.look.fonts.ui_m.line_h,
            header_h: HEADER_H * u,
            cols_h: COLS_H * u,
            row_h: ROW_H * u,
            footer_h: FOOTER_H * u,
            label_x: area.l + 16.0,
            id_x: area.l + (w * 0.30).max(200.0),
            key_x: area.l + (w * 0.56).max(400.0),
        }
    }

    /// Title, filter field, command count and the close button.
    fn paint_keys_header(&mut self, panel: &KeysPanel, layout: &PanelLayout, shown: usize) -> Hits {
        let (ui, bold) = (self.look.fonts.ui.clone(), self.look.fonts.ui_bold.clone());
        let header = layout.header();
        self.surface.fill(header, self.look.pal.chrome_bg);
        let ty = layout.text_top(header.t, layout.header_h);
        let title_w = self.text_at("Keyboard Shortcuts", &bold, layout.area.l + 16.0, ty, 300.0, self.look.pal.fg);
        let close = RectF::xywh(header.r - 40.0, header.t + 10.0, 28.0, 28.0);
        self.paint_keys_close(close, panel.hover == Some(KeysHit::Close));
        let field_l = layout.area.l + 16.0 + title_w + 24.0;
        let field = RectF::new(field_l, header.t + 10.0, (field_l + 360.0).min(close.l - 170.0).max(field_l + 80.0), header.t + 38.0);
        self.paint_keys_filter(panel, field, layout);
        self.text_at(&command_count_text(shown), &ui, field.r + 12.0, ty, close.l - field.r - 20.0, self.look.pal.muted);
        vec![(close, KeysHit::Close), (field, KeysHit::Filter)]
    }

    fn paint_keys_close(&mut self, close: RectF, hover: bool) {
        self.paint_button(close, "", false, hover);
        let bg = if hover { self.look.pal.button_hover } else { self.look.pal.button_bg };
        self.draw_x(close, self.look.pal.fg, bg);
    }

    /// The filter field, with a hint while it is empty.
    fn paint_keys_filter(&mut self, panel: &KeysPanel, field: RectF, layout: &PanelLayout) {
        self.paint_field(field, &panel.filter, true, crate::app::a11y::KEYS_FILTER);
        if panel.filter.text().is_empty() {
            let ui = self.look.fonts.ui.clone();
            self.text_at("Filter by name, id or shortcut", &ui, field.l + 7.0, layout.text_top(field.t, field.h()), field.w() - 12.0, self.look.pal.muted);
        }
    }

    fn paint_keys_column_titles(&mut self, layout: &PanelLayout) {
        let ui = self.look.fonts.ui.clone();
        let titles = layout.column_titles();
        self.surface.fill(RectF::new(titles.l, titles.b - 1.0, titles.r, titles.b), self.look.pal.border);
        let y = layout.text_top(titles.t, layout.cols_h);
        for (x, title) in [(layout.label_x, "Command"), (layout.id_x, "Id"), (layout.key_x, "Shortcut")] {
            self.text_at(title, &ui, x, y, 200.0, self.look.pal.muted);
        }
    }

    /// The rows that fit. Returns the hits of the selected row's buttons, then of the rows.
    fn paint_keys_rows(&mut self, panel: &KeysPanel, list: &[Command], layout: &PanelLayout) -> Hits {
        let mut button_hits = Vec::new();
        let mut row_hits = Vec::new();
        self.surface.push_clip(layout.body());
        let last = list.len().min(panel.scroll + layout.rows_fitting());
        for (k, i) in (panel.scroll..last).enumerate() {
            let row = layout.row(k);
            button_hits.extend(self.paint_keys_row(panel, i, list[i], row, layout));
            row_hits.push((row, KeysHit::Row(i)));
        }
        self.surface.pop_clip();
        button_hits.extend(row_hits);
        button_hits
    }

    /// One command: label, id and shortcut; the selected row also gets its buttons.
    fn paint_keys_row(&mut self, panel: &KeysPanel, i: usize, cmd: Command, row: RectF, layout: &PanelLayout) -> Hits {
        let ui = self.look.fonts.ui.clone();
        let selected = i == panel.selected;
        if selected {
            self.surface.fill(row, self.look.pal.selection_inactive);
        }
        let y = layout.text_top(row.t, layout.row_h);
        self.text_at(&cmd.plain_label(), &ui, layout.label_x, y, layout.id_x - layout.label_x - 12.0, self.look.pal.fg);
        self.text_at(cmd.id(), &ui, layout.id_x, y, layout.key_x - layout.id_x - 12.0, self.look.pal.muted);
        let (buttons_l, hits) = if selected { self.paint_keys_row_buttons(panel, i, cmd, row) } else { (row.r - 16.0, Vec::new()) };
        // The shortcut gets the room the buttons leave.
        let key_w = (buttons_l - layout.key_x - 12.0).max(60.0);
        self.paint_keys_shortcut(panel, cmd, layout.key_x, y, key_w);
        hits
    }

    /// Change, Remove and Reset, laid out right to left. Returns their left edge and hits.
    fn paint_keys_row_buttons(&mut self, panel: &KeysPanel, i: usize, cmd: Command, row: RectF) -> (f32, Hits) {
        let ui = self.look.fonts.ui.clone();
        let bound = self.keymap.chord_for(cmd).is_some();
        let changed = self.keymap.is_changed(cmd);
        let mut x = row.r - 16.0;
        let mut hits = Vec::new();
        for (label, hit, show) in [("Reset", KeysHit::Reset(i), changed), ("Remove", KeysHit::Remove(i), bound), ("Change", KeysHit::Change(i), true)] {
            if !show {
                continue;
            }
            let w = self.text_width(label, &ui) + 18.0;
            x -= w;
            let button = RectF::xywh(x, row.t + 3.0, w, row.h() - 6.0);
            self.paint_button(button, label, false, panel.hover == Some(hit));
            hits.push((button, hit));
            x -= 6.0;
        }
        (x, hits)
    }

    /// The shortcut, its default when it was changed, or the recording prompt.
    fn paint_keys_shortcut(&mut self, panel: &KeysPanel, cmd: Command, x: f32, y: f32, w: f32) {
        let (ui, bold) = (self.look.fonts.ui.clone(), self.look.fonts.ui_bold.clone());
        if panel.recording == Some(cmd) {
            self.text_at("Press the new shortcut", &bold, x, y, w, self.look.pal.accent);
            return;
        }
        let keys = self.keymap.display_for(cmd);
        let keys_w = if keys.is_empty() { 0.0 } else { self.text_at(&keys, &bold, x, y, w, self.look.pal.fg) + 10.0 };
        if self.keymap.is_changed(cmd) {
            let default = KeyChord::parse(cmd.default_keys()).map(|k| k.display()).unwrap_or_else(|| "none".into());
            self.text_at(&format!("(default: {default})"), &ui, x + keys_w, y, w - keys_w, self.look.pal.muted);
        }
    }

    fn paint_keys_scroll_thumb(&mut self, panel: &KeysPanel, total: usize, layout: &PanelLayout) {
        let rows = layout.rows_fitting();
        if total <= rows {
            return;
        }
        let body = layout.body();
        let thumb_h = (body.h() * rows as f32 / total as f32).max(20.0);
        let thumb_t = body.t + (body.h() - thumb_h) * panel.scroll as f32 / (total - rows) as f32;
        self.surface.fill(RectF::xywh(layout.area.r - 6.0, thumb_t, 4.0, thumb_h), self.look.pal.scroll_thumb);
    }

    /// The last change, the recording prompt, or the keys.
    fn paint_keys_footer(&mut self, panel: &KeysPanel, layout: &PanelLayout) {
        let ui = self.look.fonts.ui.clone();
        let foot = layout.footer();
        self.surface.fill(foot, self.look.pal.chrome_bg);
        self.surface.fill(RectF::new(foot.l, foot.t, foot.r, foot.t + 1.0), self.look.pal.border);
        let (text, color) = self.keys_footer_text(panel);
        self.text_at(&text, &ui, foot.l + 16.0, layout.text_top(foot.t, layout.footer_h), foot.w() - 32.0, color);
    }

    fn keys_footer_text(&self, panel: &KeysPanel) -> (String, Color) {
        let pal = &self.look.pal;
        match (&panel.message, panel.recording) {
            (Some((m, true)), _) => (m.clone(), pal.error),
            (_, Some(cmd)) => (format!("Press the new shortcut for {}, or Esc to cancel.", cmd.plain_label()), pal.accent),
            (Some((m, false)), None) => (format!("{m}. Saved to settings.json."), pal.fg),
            (None, None) => ("Enter or double-click: change    Shift+Delete: remove    Shift+Backspace: reset to default    Esc: close".to_string(), pal.muted),
        }
    }
}

fn command_count_text(shown: usize) -> String {
    let all = Command::ALL.len();
    if shown == all { format!("{shown} commands") } else { format!("{shown} of {all} commands") }
}
