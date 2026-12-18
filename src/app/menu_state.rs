//! Menu check marks and enabled states.

use super::App;
use crate::config::Theme;
use crate::encoding::{Encoding, LineEnding};
use crate::platform;
use crate::shortcuts::Command;
use crate::syntax::Lang;
use crate::ui::menu;

impl App {
    /// Toggle-state for menu check marks.
    pub fn menu_checked(&self, id: u16) -> bool {
        use Command::*;
        if let Some(menu::MenuAction::Language(l)) = menu::action_for_id(id) {
            if self.ws.docs.is_empty() {
                return false;
            }
            let locked = self.doc().language_locked;
            return match l {
                None => !locked,
                Some(l) => locked && self.current_lang() == l,
            };
        }
        let Some(c) = Command::from_menu_id(id) else { return false };
        if self.ws.docs.is_empty() {
            return false;
        }
        let d = self.doc();
        match c {
            WordWrap => d.word_wrap,
            LineNumbers => self.settings.line_numbers,
            HighlightLine => self.settings.highlight_current_line,
            StatusBar => self.settings.show_status_bar,
            MarkdownPreview => d.preview,
            IndentSpaces => d.editor.insert_spaces,
            IndentTabs => !d.editor.insert_spaces,
            IndentSize2 => d.editor.tab_width == 2,
            IndentSize3 => d.editor.tab_width == 3,
            IndentSize4 => d.editor.tab_width == 4,
            IndentSize8 => d.editor.tab_width == 8,
            IndentDefault => d.indent.is_none(),
            ThemeLight => self.settings.theme == Theme::Light,
            ThemeDark => self.settings.theme == Theme::Dark,
            ThemeSystem => self.settings.theme == Theme::System,
            EolCrlf => d.line_ending == LineEnding::CrLf,
            EolLf => d.line_ending == LineEnding::Lf,
            EolCr => d.line_ending == LineEnding::Cr,
            EncUtf8 => d.encoding == Encoding::Utf8,
            EncUtf8Bom => d.encoding == Encoding::Utf8Bom,
            EncUtf16Le => matches!(d.encoding, Encoding::Utf16Le | Encoding::Utf16LeBom),
            EncUtf16Be => matches!(d.encoding, Encoding::Utf16Be | Encoding::Utf16BeBom),
            EncAnsi => d.encoding == Encoding::Windows1252,
            CompareIgnoreWs => self.compare.as_ref().is_some_and(|c| c.opts.ignore_whitespace),
            CompareIgnoreCase => self.compare.as_ref().is_some_and(|c| c.opts.ignore_case),
            ExplorerMenu => platform::is_packaged() || platform::context_menu_installed(),
            _ => false,
        }
    }

    pub fn menu_enabled(&self, id: u16) -> bool {
        use Command::*;
        let Some(c) = Command::from_menu_id(id) else { return true };
        if self.ws.docs.is_empty() {
            return true;
        }
        let d = self.doc();
        match c {
            Undo => d.editor.can_undo(),
            Redo => d.editor.can_redo(),
            ReopenClosed => !self.ws.closed.is_empty(),
            Reload | ReopenUtf8 | ReopenUtf16Le | ReopenUtf16Be | ReopenAnsi | CopyPath | OpenFolder => d.path.is_some(),
            NextDiff | PrevDiff | CompareRefresh | CloseCompare => self.compare.is_some(),
            MarkdownPreview => self.current_lang() == Lang::Markdown || d.preview,
            ExplorerMenu => !platform::is_packaged(),
            _ => true,
        }
    }
}
