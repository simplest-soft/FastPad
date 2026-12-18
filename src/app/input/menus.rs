//! Context menus, focus regions, menu commands, status-bar clicks and saved settings.

use crate::app::logic::StatusKind;
use crate::app::{App, Focus};
use crate::platform;
use crate::shortcuts::Command;
use crate::ui::gfx::RectF;
use windows::Win32::UI::WindowsAndMessaging::*;

impl App {
    pub(super) fn tab_context_menu(&mut self, i: usize) {
        self.activate(i);
        let has_path = self.doc().path.is_some();
        let mut items: Vec<Option<Command>> =
            vec![Some(Command::CloseTab), Some(Command::CloseOthers), Some(Command::CloseAll), None, Some(Command::ReopenClosed), None, Some(Command::Save), Some(Command::SaveAs)];
        if has_path {
            items.extend([None, Some(Command::CopyPath), Some(Command::OpenFolder), Some(Command::Reload)]);
        }
        items.extend([None, Some(Command::Compare)]);
        self.popup_commands(&items);
    }

    pub(super) fn text_context_menu(&mut self) {
        let mut items = vec![
            Some(Command::Undo),
            Some(Command::Redo),
            None,
            Some(Command::Cut),
            Some(Command::Copy),
            Some(Command::Paste),
            None,
            Some(Command::SelectAll),
            None,
            Some(Command::UpperCase),
            Some(Command::LowerCase),
            None,
            Some(Command::FormatDocument),
        ];
        if self.preview_visible() || self.current_lang() == crate::syntax::Lang::Markdown {
            items.push(Some(Command::MarkdownPreview));
        }
        self.popup_commands(&items);
    }

    /// Whether a find, replace or go-to field has keyboard focus.
    pub fn bar_focused(&self) -> bool {
        matches!(self.focus, Focus::Find | Focus::Replace | Focus::Goto | Focus::FindButton(_)) && self.find.bar_height() > 0.0
    }

    /// F6 (Shift+F6 backwards): moves focus between the editor, the open find or go-to bar and
    /// the Markdown preview.
    pub fn cycle_region(&mut self, back: bool) -> bool {
        let regions = self.f6_regions();
        if regions.len() < 2 {
            return false;
        }
        let i = self.region_of(self.focus);
        let n = regions.len();
        self.focus = regions[if back { (i + n - 1) % n } else { (i + 1) % n }];
        // The preview starts with the pane itself; Tab goes to its first link.
        if self.focus == Focus::Preview {
            self.preview.focus_link = None;
        }
        self.invalidate();
        true
    }

    /// Shift+F10 or the Menu key: the editor's context menu, at the caret.
    pub fn keyboard_context_menu(&mut self) {
        if self.focus != Focus::Editor || self.keys.is_some() || self.compare.is_some() {
            return;
        }
        let r = self.caret_rects.first().copied().filter(|r| self.geom.text.contains(r.l, r.t)).unwrap_or(RectF::xywh(self.geom.text.l, self.geom.text.t, 0.0, 0.0));
        let mut pt = windows::Win32::Foundation::POINT { x: (r.l * self.scale) as i32, y: (r.b * self.scale) as i32 };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.hwnd, &mut pt);
        }
        self.popup_at = Some((pt.x, pt.y));
        self.text_context_menu();
    }

    fn popup_commands(&mut self, items: &[Option<Command>]) {
        let menu = crate::ui::menu::build_popup(items, &self.keymap);
        crate::ui::menu::update_states(menu, &|id| self.menu_checked(id), &|id| self.menu_enabled(id));
        let mut pt = windows::Win32::Foundation::POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        if let Some((x, y)) = self.popup_at.take() {
            pt = windows::Win32::Foundation::POINT { x, y };
        }
        let id = platform::track_popup(self.hwnd, menu, pt.x, pt.y);
        unsafe {
            let _ = DestroyMenu(menu);
        }
        if id != 0 {
            self.on_menu_command(id as u16);
        }
    }

    pub fn on_menu_command(&mut self, id: u16) {
        match crate::ui::menu::action_for_id(id) {
            Some(crate::ui::menu::MenuAction::Command(c)) => self.exec(c),
            Some(crate::ui::menu::MenuAction::Language(l)) => self.set_language(l),
            None => {}
        }
    }

    pub(in crate::app) fn status_click(&mut self, k: StatusKind) {
        let items: Vec<Option<Command>> = match k {
            StatusKind::Encoding => vec![
                Some(Command::EncUtf8),
                Some(Command::EncUtf8Bom),
                Some(Command::EncUtf16Le),
                Some(Command::EncUtf16Be),
                Some(Command::EncAnsi),
                None,
                Some(Command::ReopenUtf8),
                Some(Command::ReopenUtf16Le),
                Some(Command::ReopenUtf16Be),
                Some(Command::ReopenAnsi),
            ],
            StatusKind::LineEnding => vec![Some(Command::EolCrlf), Some(Command::EolLf), Some(Command::EolCr)],
            StatusKind::Indent => vec![
                Some(Command::IndentSpaces),
                Some(Command::IndentTabs),
                None,
                Some(Command::IndentSize2),
                Some(Command::IndentSize3),
                Some(Command::IndentSize4),
                Some(Command::IndentSize8),
                None,
                Some(Command::IndentDetect),
                Some(Command::IndentDefault),
                None,
                Some(Command::FormatDocument),
                Some(Command::Reindent),
                Some(Command::TabsToSpaces),
                Some(Command::SpacesToTabs),
            ],
            StatusKind::Wrap => {
                self.exec(Command::WordWrap);
                return;
            }
            StatusKind::Position => {
                self.exec(Command::GoToLine);
                return;
            }
            StatusKind::Language => {
                let menu = crate::ui::menu::build_language_popup(&self.keymap);
                crate::ui::menu::update_states(menu, &|id| self.menu_checked(id), &|id| self.menu_enabled(id));
                let mut pt = windows::Win32::Foundation::POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                let id = platform::track_popup(self.hwnd, menu, pt.x, pt.y);
                unsafe {
                    let _ = DestroyMenu(menu);
                }
                if id != 0 {
                    self.on_menu_command(id as u16);
                }
                return;
            }
            _ => return,
        };
        self.popup_commands(&items);
    }

    /// Writes one key of settings.json, keeping the rest of the file (and comments) intact
    /// where possible.
    pub fn save_setting(&mut self, key: &str, value: serde_json::Value) {
        let path = self.settings_path.clone();
        let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "{\n}\n".to_string());
        let new = crate::config::set_key(&text, key, &value);
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Err(e) = crate::storage::atomic_write(&path, new.as_bytes()) {
            self.set_status(format!("Cannot save settings: {e}"));
        }
    }
}
