//! Light, dark and high-contrast colour palettes.
//!
//! Text colours keep a contrast of at least 4.5:1 with the backgrounds they are drawn on, and
//! control outlines at least 3:1 (WCAG 2.2 AA); `tests/a11y.rs` checks this.

use super::gfx::{Color, rgb};
use crate::syntax::{TOK_COUNT, Tok};

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color,
    pub fg: Color,
    pub muted: Color,
    pub gutter_bg: Color,
    pub gutter_fg: Color,
    pub gutter_fg_active: Color,
    pub current_line: Color,
    pub selection: Color,
    pub selection_inactive: Color,
    /// Text drawn on the selection (syntax colours are not used there).
    pub selection_fg: Color,
    /// Outline of the selection in the focused editor: the selection background alone is too
    /// close to the page background to see (WCAG 1.4.11).
    pub selection_border: Color,
    /// Outline of the selection while the editor does not have focus.
    pub selection_border_inactive: Color,
    pub caret: Color,
    pub find_match: Color,
    pub find_current: Color,
    /// Outline of find matches, so they are not shown by colour alone.
    pub find_border: Color,
    pub chrome_bg: Color,
    pub tab_active_bg: Color,
    pub tab_hover_bg: Color,
    pub tab_fg: Color,
    pub tab_fg_inactive: Color,
    pub accent: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub status_hover: Color,
    pub border: Color,
    pub scroll_thumb: Color,
    pub scroll_thumb_hover: Color,
    pub input_bg: Color,
    pub input_border: Color,
    pub button_bg: Color,
    pub button_hover: Color,
    pub button_on: Color,
    pub error: Color,
    pub diff_added: Color,
    pub diff_deleted: Color,
    pub diff_modified: Color,
    pub diff_char: Color,
    pub diff_filler: Color,
    pub link: Color,
    pub code_bg: Color,
    pub quote_bar: Color,
    pub tokens: [Color; TOK_COUNT],
    /// Built from the Windows high-contrast system colours.
    pub high_contrast: bool,
}

/// Extra palette slots after the syntax tokens.
pub const SLOT_MUTED: usize = TOK_COUNT;
pub const SLOT_LINK: usize = TOK_COUNT + 1;
pub const SLOT_ACCENT: usize = TOK_COUNT + 2;
pub const SLOT_ERROR: usize = TOK_COUNT + 3;
pub const SLOT_FG: usize = TOK_COUNT + 4;

impl Palette {
    pub fn light() -> Palette {
        let mut tokens = [rgb(0x1F1F1F); TOK_COUNT];
        let set = |t: &mut [Color; TOK_COUNT], k: Tok, c: u32| t[k as usize] = rgb(c);
        set(&mut tokens, Tok::Keyword, 0x0000C8);
        set(&mut tokens, Tok::Type, 0x1F7590);
        set(&mut tokens, Tok::Function, 0x795E26);
        set(&mut tokens, Tok::String, 0xA31515);
        set(&mut tokens, Tok::Number, 0x087B4F);
        set(&mut tokens, Tok::Comment, 0x008000);
        set(&mut tokens, Tok::Preproc, 0xAF00DB);
        set(&mut tokens, Tok::Punct, 0x555555);
        set(&mut tokens, Tok::Tag, 0x800000);
        set(&mut tokens, Tok::Attribute, 0xC04040);
        set(&mut tokens, Tok::Variable, 0x001080);
        set(&mut tokens, Tok::Constant, 0x0070C1);
        set(&mut tokens, Tok::Heading, 0x0451A5);
        set(&mut tokens, Tok::Emphasis, 0x7B3F00);
        set(&mut tokens, Tok::Link, 0x0066CC);
        set(&mut tokens, Tok::Code, 0x6B4E16);
        set(&mut tokens, Tok::Escape, 0xD00000);
        set(&mut tokens, Tok::Selected, 0x000000);
        Palette {
            dark: false,
            bg: rgb(0xFFFFFF),
            fg: rgb(0x1F1F1F),
            muted: rgb(0x666666),
            gutter_bg: rgb(0xFFFFFF),
            gutter_fg: rgb(0x737373),
            gutter_fg_active: rgb(0x2B2B2B),
            current_line: rgb(0xF3F6FA),
            selection: rgb(0xADD6FF),
            selection_inactive: rgb(0xE0E6EE),
            selection_fg: rgb(0x000000),
            selection_border: rgb(0x0063B1),
            selection_border_inactive: rgb(0x767676),
            caret: rgb(0x000000),
            find_match: rgb(0xFFE38A),
            find_current: rgb(0xFFB347),
            find_border: rgb(0x9A6B00),
            chrome_bg: rgb(0xF0F0F0),
            tab_active_bg: rgb(0xFFFFFF),
            tab_hover_bg: rgb(0xE4E4E4),
            tab_fg: rgb(0x1F1F1F),
            tab_fg_inactive: rgb(0x5A5A5A),
            accent: rgb(0x2B6CE0),
            status_bg: rgb(0xF0F0F0),
            status_fg: rgb(0x3A3A3A),
            status_hover: rgb(0xDADADA),
            border: rgb(0xD6D6D6),
            scroll_thumb: rgb(0x949494),
            scroll_thumb_hover: rgb(0x767676),
            input_bg: rgb(0xFFFFFF),
            input_border: rgb(0x8A8A8A),
            button_bg: rgb(0xE8E8E8),
            button_hover: rgb(0xD8D8D8),
            button_on: rgb(0xBFD7F5),
            error: rgb(0xC42B1C),
            diff_added: rgb(0xDDF4DD),
            diff_deleted: rgb(0xFADADA),
            diff_modified: rgb(0xFFF2CC),
            diff_char: rgb(0xF2C14E),
            diff_filler: rgb(0xF2F2F2),
            link: rgb(0x0066CC),
            code_bg: rgb(0xF3F3F3),
            quote_bar: rgb(0x949494),
            tokens,
            high_contrast: false,
        }
    }

    pub fn dark() -> Palette {
        let mut tokens = [rgb(0xD4D4D4); TOK_COUNT];
        let set = |t: &mut [Color; TOK_COUNT], k: Tok, c: u32| t[k as usize] = rgb(c);
        set(&mut tokens, Tok::Keyword, 0x569CD6);
        set(&mut tokens, Tok::Type, 0x4EC9B0);
        set(&mut tokens, Tok::Function, 0xDCDCAA);
        set(&mut tokens, Tok::String, 0xCE9178);
        set(&mut tokens, Tok::Number, 0xB5CEA8);
        set(&mut tokens, Tok::Comment, 0x73A85E);
        set(&mut tokens, Tok::Preproc, 0xC586C0);
        set(&mut tokens, Tok::Punct, 0xA0A0A0);
        set(&mut tokens, Tok::Tag, 0x569CD6);
        set(&mut tokens, Tok::Attribute, 0x9CDCFE);
        set(&mut tokens, Tok::Variable, 0x9CDCFE);
        set(&mut tokens, Tok::Constant, 0x4FC1FF);
        set(&mut tokens, Tok::Heading, 0x569CD6);
        set(&mut tokens, Tok::Emphasis, 0xE5C07B);
        set(&mut tokens, Tok::Link, 0x4DAAFC);
        set(&mut tokens, Tok::Code, 0xD7BA7D);
        set(&mut tokens, Tok::Escape, 0xE57B7B);
        set(&mut tokens, Tok::Selected, 0xFFFFFF);
        Palette {
            dark: true,
            bg: rgb(0x1E1E1E),
            fg: rgb(0xD4D4D4),
            muted: rgb(0xABABAB),
            gutter_bg: rgb(0x1E1E1E),
            gutter_fg: rgb(0x858D96),
            gutter_fg_active: rgb(0xCCCCCC),
            current_line: rgb(0x2A2D2E),
            selection: rgb(0x264F78),
            selection_inactive: rgb(0x3A3D41),
            selection_fg: rgb(0xFFFFFF),
            selection_border: rgb(0x569CD6),
            selection_border_inactive: rgb(0x8A8A8A),
            caret: rgb(0xAEAFAD),
            find_match: rgb(0x613214),
            find_current: rgb(0x7A5200),
            find_border: rgb(0xD7A54A),
            chrome_bg: rgb(0x252526),
            tab_active_bg: rgb(0x1E1E1E),
            tab_hover_bg: rgb(0x2D2D2D),
            tab_fg: rgb(0xFFFFFF),
            tab_fg_inactive: rgb(0x9D9D9D),
            accent: rgb(0x3794FF),
            status_bg: rgb(0x252526),
            status_fg: rgb(0xCCCCCC),
            status_hover: rgb(0x3A3A3A),
            border: rgb(0x3C3C3C),
            scroll_thumb: rgb(0x6E6E6E),
            scroll_thumb_hover: rgb(0x8A8A8A),
            input_bg: rgb(0x3C3C3C),
            input_border: rgb(0x8A8A8A),
            button_bg: rgb(0x333333),
            button_hover: rgb(0x454545),
            button_on: rgb(0x094771),
            error: rgb(0xF48771),
            diff_added: rgb(0x23381F),
            diff_deleted: rgb(0x4B1818),
            diff_modified: rgb(0x3D3520),
            diff_char: rgb(0x6B500F),
            diff_filler: rgb(0x262626),
            link: rgb(0x4DAAFC),
            code_bg: rgb(0x2A2A2A),
            quote_bar: rgb(0x6E6E6E),
            tokens,
            high_contrast: false,
        }
    }

    /// A palette from the Windows high-contrast (contrast theme) system colours, given by
    /// `sys(index)` with the `GetSysColor` indexes. No syntax colours: text is in the window
    /// text colour, links in the hyperlink colour, and selections in the highlight colours.
    pub fn high_contrast(sys: &dyn Fn(i32) -> Color) -> Palette {
        const WINDOW: i32 = 5;
        const WINDOW_TEXT: i32 = 8;
        const HIGHLIGHT: i32 = 13;
        const HIGHLIGHT_TEXT: i32 = 14;
        const BTN_FACE: i32 = 15;
        const GRAY_TEXT: i32 = 17;
        const BTN_TEXT: i32 = 18;
        const HOT_LIGHT: i32 = 26;
        let (bg, fg, hi, hi_fg) = (sys(WINDOW), sys(WINDOW_TEXT), sys(HIGHLIGHT), sys(HIGHLIGHT_TEXT));
        let (face, face_fg, link, gray) = (sys(BTN_FACE), sys(BTN_TEXT), sys(HOT_LIGHT), sys(GRAY_TEXT));
        let mut tokens = [fg; TOK_COUNT];
        tokens[Tok::Link as usize] = link;
        tokens[Tok::Selected as usize] = hi_fg;
        Palette {
            dark: super::gfx::luminance(bg) < 0.5,
            bg,
            fg,
            muted: gray,
            gutter_bg: bg,
            gutter_fg: fg,
            gutter_fg_active: fg,
            current_line: bg,
            selection: hi,
            selection_inactive: hi,
            selection_fg: hi_fg,
            selection_border: hi,
            selection_border_inactive: hi,
            caret: fg,
            find_match: bg,
            find_current: hi,
            find_border: fg,
            chrome_bg: face,
            tab_active_bg: bg,
            tab_hover_bg: face,
            tab_fg: face_fg,
            tab_fg_inactive: face_fg,
            accent: hi,
            status_bg: face,
            status_fg: face_fg,
            status_hover: face,
            border: face_fg,
            scroll_thumb: face_fg,
            scroll_thumb_hover: hi,
            input_bg: bg,
            input_border: fg,
            button_bg: face,
            button_hover: face,
            button_on: hi,
            error: fg,
            diff_added: bg,
            diff_deleted: bg,
            diff_modified: bg,
            diff_char: hi,
            diff_filler: face,
            link,
            code_bg: bg,
            quote_bar: fg,
            tokens,
            high_contrast: true,
        }
    }

    /// Colours by drawing-effect slot.
    pub fn slots(&self) -> Vec<Color> {
        let mut v = self.tokens.to_vec();
        v[Tok::Normal as usize] = self.fg;
        v.push(self.muted);
        v.push(self.link);
        v.push(self.accent);
        v.push(self.error);
        v.push(self.fg);
        v
    }
}
