//! Application state and commands.

mod actions;
mod appearance;
mod caret;
mod commands;
mod documents;
mod files;
mod menu_state;
mod session;

pub use look::make_fonts;
pub use session::{load_window_file, save_window_file, start_persister};

pub mod a11y;
pub mod bench;
pub mod caret_blink;
pub mod chrome;
pub mod compare;
pub mod find;
pub mod input;
pub mod keys;
pub mod logic;
pub mod look;
pub mod paint;
pub mod persistence;
pub mod preview;
pub mod settings_file;
pub mod textinput;
pub mod work;
pub mod workspace;

use crate::config::Settings;
use crate::document::Document;
use crate::platform;
use crate::shortcuts::Keymap;
use crate::ui::editor_view::{EditorView, Metrics};
use crate::ui::gfx::{Dw, RectF, Surface};
use std::path::PathBuf;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_WORK: u32 = WM_APP + 1;
pub const WM_APP_PERSIST: u32 = WM_APP + 2;
pub const WM_APP_STARTUP: u32 = WM_APP + 3;
pub const WM_APP_HIGHLIGHT: u32 = WM_APP + 4;
/// Settings problems to report: shown from the message loop, outside the app borrow and after
/// the window is visible.
pub const WM_APP_SETTINGS_ERRORS: u32 = WM_APP + 5;

pub const TIMER_BLINK: usize = 1;
pub const TIMER_CHECKPOINT: usize = 2;
pub const TIMER_AUTOSCROLL: usize = 3;
pub const TIMER_HIGHLIGHT: usize = 4;
pub const TIMER_SETTINGS_RETRY: usize = 5;
pub const BLINK_MS: u32 = 530;
pub use caret_blink::BLINK_STOP_MS;

pub const TAB_H: f32 = 32.0;
pub const STATUS_H: f32 = 24.0;
pub const SCROLL_W: f32 = 14.0;

/// Fonts and their metrics.
pub struct Fonts {
    pub editor: IDWriteTextFormat,
    pub ui: IDWriteTextFormat,
    pub ui_bold: IDWriteTextFormat,
    pub m: Metrics,
    pub ui_m: Metrics,
}

/// Areas of the window (DIPs), recomputed on every layout.
#[derive(Clone, Debug, Default)]
pub struct Geom {
    pub tab_bar: RectF,
    pub find_bar: Option<RectF>,
    pub content: RectF,
    pub editor: RectF,
    pub gutter: RectF,
    pub text: RectF,
    pub vscroll: RectF,
    pub hscroll: Option<RectF>,
    pub preview: Option<RectF>,
    pub divider: Option<RectF>,
    pub preview_button: Option<RectF>,
    pub status: Option<RectF>,
    pub tabs: Vec<logic::TabSlot>,
    pub tab_close: Vec<RectF>,
    pub new_tab: RectF,
    pub status_hits: Vec<(RectF, logic::StatusKind)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Editor,
    Find,
    Replace,
    Goto,
    /// The Markdown preview (reached with F6).
    Preview,
    /// A button of the find or go-to bar (reached with Tab from a field).
    FindButton(find::FindButton),
    /// An item of the tab strip (F6): a tab by index, then New tab, then the preview toggle.
    TabStrip(usize),
    /// A clickable status-bar item (F6).
    Status(logic::StatusKind),
    /// The right side of the comparison (the left side is `Editor`).
    CompareRight,
    /// A button of the compare view's toolbar.
    CompareButton(compare::CompareButton),
}

/// Startup timestamps (ms since process creation).
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct StartupTimes {
    pub process_init_ms: f64,
    pub first_visible_ms: f64,
    pub first_interactive_ms: f64,
    pub session_restored_ms: f64,
    pub tabs: usize,
    pub private_bytes: usize,
}

pub struct App {
    pub hwnd: HWND,
    pub dw: Dw,
    pub surface: Surface,
    pub scale: f32,
    pub client: (f32, f32),
    pub settings: Settings,
    pub settings_path: PathBuf,
    pub keymap: Keymap,
    /// Palette, fonts, zoom and the Windows accessibility settings that change them.
    pub look: look::Appearance,
    pub data_dir: PathBuf,
    /// The open documents, their highlighters and the closed-tab history.
    pub ws: workspace::Workspace,
    /// The persistence thread and the session state it keeps.
    pub persist: persistence::Persistence,
    pub view: EditorView,
    pub find: find::FindState,
    pub compare: Option<compare::CompareState>,
    /// The keyboard shortcuts editor, while it is open.
    pub keys: Option<keys::KeysPanel>,
    pub preview: preview::PreviewState,
    pub status_msg: String,
    pub caret: caret_blink::CaretBlink,
    pub focused: bool,
    pub frame_dirty: bool,
    pub caret_rects: Vec<RectF>,
    /// Where the next popup menu opens (screen pixels), instead of at the mouse pointer.
    pub popup_at: Option<(i32, i32)>,
    /// The hidden system caret (x, y, width, height in pixels).
    pub sys_caret: Option<(i32, i32, i32, i32)>,
    pub mouse: input::MouseState,
    pub goal_cols: Option<Vec<usize>>,
    pub work: work::Workers,
    pub tab_scroll: f32,
    pub geom: Geom,
    pub focus: Focus,
    pub copied_whole_line: Option<String>,
    pub menu: HMENU,
    pub startup: StartupTimes,
    /// What UI Automation clients see, and where fields and status items were painted.
    pub uia: a11y::UiaState,
    pub settings_errors: Vec<String>,
    pub bench: bench::BenchState,
    pub lcache: paint::LayoutCache,
    /// What each editor row showed in the last GDI frame (rows that did not change are skipped).
    pub row_memo: Option<paint::RowMemo>,
    /// Unknown keys underlined in settings.json (see `settings_file`).
    pub settings_marks: settings_file::Marks,
    /// The tooltip shown while the mouse is over an underlined key: (text, x, y) in DIPs.
    pub hover_tip: Option<(String, f32, f32)>,
}

pub fn default_font_size_dip(pt: f32) -> f32 {
    pt * 96.0 / 72.0
}

impl App {
    pub fn new(hwnd: HWND, data_dir: PathBuf, settings: Settings, settings_errors: Vec<String>, scale: f32) -> App {
        let dw = Dw::new().expect("DirectWrite");
        let renderer_env = std::env::var("LIGHTPAD_RENDERER").ok().map(|s| s.to_ascii_lowercase());
        let use_d2d = match renderer_env.as_deref() {
            Some("direct2d") | Some("d2d") => true,
            Some("gdi") => false,
            _ => settings.renderer == crate::config::Renderer::Direct2D,
        };
        let surface = if use_d2d { Surface::new_d2d().unwrap_or_else(|_| Surface::new_gdi()) } else { Surface::new_gdi() };
        let (keymap, key_errors) = Keymap::build(&settings.shortcuts);
        let look = look::Appearance::new(&dw, &settings, look::theme_is_dark(settings.theme, platform::system_prefers_dark));
        let mut errors = settings_errors;
        errors.extend(key_errors);
        let settings_path = data_dir.join("settings.json");
        let (tx, rx) = std::sync::mpsc::channel();
        App {
            hwnd,
            look,
            dw,
            surface,
            scale,
            client: (800.0, 600.0),
            persist: persistence::Persistence::default(),
            ws: workspace::Workspace::new(if settings.remember_closed_tabs { settings.closed_tab_history } else { 0 }),
            settings,
            settings_path,
            keymap,
            data_dir,
            view: EditorView::default(),
            find: find::FindState::default(),
            compare: None,
            keys: None,
            preview: preview::PreviewState::default(),
            status_msg: String::new(),
            caret: caret_blink::CaretBlink::default(),
            focused: true,
            frame_dirty: true,
            caret_rects: Vec::new(),
            mouse: input::MouseState::default(),
            goal_cols: None,
            work: work::Workers::new(tx, rx),
            tab_scroll: 0.0,
            geom: Geom::default(),
            focus: Focus::Editor,
            copied_whole_line: None,
            menu: HMENU::default(),
            startup: StartupTimes::default(),
            uia: Default::default(),
            popup_at: None,
            sys_caret: None,
            settings_errors: errors,
            bench: bench::BenchState::default(),
            lcache: paint::LayoutCache::default(),
            row_memo: None,
            settings_marks: settings_file::Marks::default(),
            hover_tip: None,
        }
    }

    // ------------------------------------------------------------------ basics

    pub fn invalidate(&mut self) {
        self.frame_dirty = true;
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn doc(&self) -> &Document {
        self.ws.docs.current()
    }

    pub fn doc_mut(&mut self) -> &mut Document {
        self.ws.docs.current_mut()
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        // Screen readers announce status messages (results of find, replace, save...).
        crate::a11y::uia::announce(&self.uia.shared, &self.status_msg);
        self.invalidate();
    }

    pub fn wrap_on(&self) -> bool {
        self.ws.docs.get(self.ws.docs.active()).is_some_and(|d| d.word_wrap)
    }
}
