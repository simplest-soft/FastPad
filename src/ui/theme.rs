//! Light and dark colour palettes.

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
    pub caret: Color,
    pub find_match: Color,
    pub find_current: Color,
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
        set(&mut tokens, Tok::Type, 0x267F99);
        set(&mut tokens, Tok::Function, 0x795E26);
        set(&mut tokens, Tok::String, 0xA31515);
        set(&mut tokens, Tok::Number, 0x098658);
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
        set(&mut tokens, Tok::Escape, 0xEE0000);
        Palette {
            dark: false,
            bg: rgb(0xFFFFFF),
            fg: rgb(0x1F1F1F),
            muted: rgb(0x6E6E6E),
            gutter_bg: rgb(0xFFFFFF),
            gutter_fg: rgb(0x9A9A9A),
            gutter_fg_active: rgb(0x2B2B2B),
            current_line: rgb(0xF3F6FA),
            selection: rgb(0xADD6FF),
            selection_inactive: rgb(0xE0E6EE),
            caret: rgb(0x000000),
            find_match: rgb(0xFFE38A),
            find_current: rgb(0xFFB347),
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
            scroll_thumb: rgb(0xC8C8C8),
            scroll_thumb_hover: rgb(0xA8A8A8),
            input_bg: rgb(0xFFFFFF),
            input_border: rgb(0xB8B8B8),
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
            quote_bar: rgb(0xD0D0D0),
            tokens,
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
        set(&mut tokens, Tok::Comment, 0x6A9955);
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
        set(&mut tokens, Tok::Escape, 0xD16969);
        Palette {
            dark: true,
            bg: rgb(0x1E1E1E),
            fg: rgb(0xD4D4D4),
            muted: rgb(0x9A9A9A),
            gutter_bg: rgb(0x1E1E1E),
            gutter_fg: rgb(0x6E7681),
            gutter_fg_active: rgb(0xCCCCCC),
            current_line: rgb(0x2A2D2E),
            selection: rgb(0x264F78),
            selection_inactive: rgb(0x3A3D41),
            caret: rgb(0xAEAFAD),
            find_match: rgb(0x613214),
            find_current: rgb(0x9E6A03),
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
            scroll_thumb: rgb(0x4A4A4A),
            scroll_thumb_hover: rgb(0x6A6A6A),
            input_bg: rgb(0x3C3C3C),
            input_border: rgb(0x5A5A5A),
            button_bg: rgb(0x333333),
            button_hover: rgb(0x454545),
            button_on: rgb(0x094771),
            error: rgb(0xF48771),
            diff_added: rgb(0x23381F),
            diff_deleted: rgb(0x4B1818),
            diff_modified: rgb(0x3D3520),
            diff_char: rgb(0x7A5C12),
            diff_filler: rgb(0x262626),
            link: rgb(0x4DAAFC),
            code_bg: rgb(0x2A2A2A),
            quote_bar: rgb(0x555555),
            tokens,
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
