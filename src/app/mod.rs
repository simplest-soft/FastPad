//! Application state and commands.

pub mod a11y;
pub mod bench;
pub mod chrome;
pub mod compare;
pub mod find;
pub mod input;
pub mod keys;
pub mod logic;
pub mod paint;
pub mod preview;
pub mod settings_file;
pub mod textinput;
pub mod work;

use crate::config::{RestoreMode, Settings, Theme};
use crate::document::{DiskState, Document, canonical_key};
use crate::editor::Selection;
use crate::editor::ops::CaseKind;
use crate::encoding::{Encoding, LineEnding, first_unencodable};
use crate::platform::{self, Answer, Buttons, Icon};
use crate::recovery::RecoveryStore;
use crate::session::{LoadedSession, PersistEvent, PersistMsg, Persister, SessionData, SessionDb, TabMeta, WindowPlacement};
use crate::shortcuts::{Command, Keymap};
use crate::syntax::{Highlighter, Lang};
use crate::tabs::{ClosedHistory, ClosedTab, Tabs};
use crate::ui::editor_view::{EditorView, Metrics};
use crate::ui::gfx::{Color, Dw, RectF, Surface};
use crate::ui::menu;
use crate::ui::theme::Palette;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Instant;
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
pub const BLINK_STOP_MS: u128 = 10_000;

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
    pub pal: Palette,
    pub slots: Vec<Color>,
    pub data_dir: PathBuf,
    pub docs: Tabs<Document>,
    pub hl: HashMap<u64, Highlighter>,
    pub next_doc_id: u64,
    pub closed: ClosedHistory,
    pub view: EditorView,
    pub fonts: Fonts,
    pub font_gen: u64,
    pub zoom: f32,
    pub persister: Option<Persister>,
    pub persist_rx: Option<Receiver<PersistEvent>>,
    pub find: find::FindState,
    pub compare: Option<compare::CompareState>,
    /// The keyboard shortcuts editor, while it is open.
    pub keys: Option<keys::KeysPanel>,
    pub preview: preview::PreviewState,
    pub status_msg: String,
    pub caret_on: bool,
    pub last_input: Instant,
    pub blinking: bool,
    pub focused: bool,
    pub frame_dirty: bool,
    pub caret_rects: Vec<RectF>,
    /// Where the next popup menu opens (screen pixels), instead of at the mouse pointer.
    pub popup_at: Option<(i32, i32)>,
    /// The hidden system caret (x, y, width, height in pixels).
    pub sys_caret: Option<(i32, i32, i32, i32)>,
    /// One-line fields as last painted (node id, line area, x of each character boundary).
    pub a11y_fields: Vec<(u32, RectF, Vec<f32>)>,
    /// The caret of the focused field, as last painted.
    pub field_caret: Option<RectF>,
    pub mouse: input::MouseState,
    pub goal_cols: Option<Vec<usize>>,
    pub work: work::Workers,
    pub tab_scroll: f32,
    pub geom: Geom,
    pub focus: Focus,
    pub copied_whole_line: Option<String>,
    pub menu: HMENU,
    pub startup: StartupTimes,
    pub crashed_previously: bool,
    pub restored: bool,
    pub last_checkpoint_us: u64,
    pub pending_paths: Vec<PathBuf>,
    pub dark: bool,
    /// What UI Automation clients see (shared with the providers' threads).
    pub uia: crate::a11y::SharedRef,
    /// Status bar items as last painted (area, kind, text), for UI Automation.
    pub a11y_status: Vec<(RectF, logic::StatusKind, String)>,
    /// Windows accessibility settings followed (contrast theme, caret, text size).
    pub a11y: platform::A11ySettings,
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
        let dark = match settings.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => platform::system_prefers_dark(),
        };
        let pal = if dark { Palette::dark() } else { Palette::light() };
        let fonts = make_fonts(&dw, &settings, 0.0, 1.0);
        let mut errors = settings_errors;
        errors.extend(key_errors);
        let settings_path = data_dir.join("settings.json");
        let (tx, rx) = std::sync::mpsc::channel();
        App {
            hwnd,
            slots: pal.slots(),
            pal,
            dw,
            surface,
            scale,
            client: (800.0, 600.0),
            closed: ClosedHistory::new(if settings.remember_closed_tabs { settings.closed_tab_history } else { 0 }),
            settings,
            settings_path,
            keymap,
            data_dir,
            docs: Tabs::new(),
            hl: HashMap::new(),
            next_doc_id: 1,
            view: EditorView::default(),
            fonts,
            font_gen: 1,
            zoom: 0.0,
            persister: None,
            persist_rx: None,
            find: find::FindState::default(),
            compare: None,
            keys: None,
            preview: preview::PreviewState::default(),
            status_msg: String::new(),
            caret_on: true,
            last_input: Instant::now(),
            blinking: false,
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
            crashed_previously: false,
            restored: false,
            last_checkpoint_us: 0,
            pending_paths: Vec::new(),
            dark,
            a11y: platform::A11ySettings::default(),
            uia: Default::default(),
            popup_at: None,
            sys_caret: None,
            a11y_fields: Vec::new(),
            field_caret: None,
            a11y_status: Vec::new(),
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
        self.docs.current()
    }

    pub fn doc_mut(&mut self) -> &mut Document {
        self.docs.current_mut()
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        // Screen readers announce status messages (results of find, replace, save...).
        crate::a11y::uia::announce(&self.uia, &self.status_msg);
        self.invalidate();
    }

    fn new_doc_id(&mut self) -> u64 {
        let id = self.next_doc_id;
        self.next_doc_id += 1;
        id
    }

    pub fn wrap_on(&self) -> bool {
        self.docs.get(self.docs.active()).is_some_and(|d| d.word_wrap)
    }

    /// Applies the theme (after a settings or system change).
    pub fn apply_theme(&mut self) {
        let dark = match self.settings.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => platform::system_prefers_dark(),
        };
        // A Windows contrast theme overrides the app theme.
        self.pal = if self.a11y.high_contrast {
            Palette::high_contrast(&platform::sys_color)
        } else if dark {
            Palette::dark()
        } else {
            Palette::light()
        };
        let dark = self.pal.dark;
        self.dark = dark;
        self.slots = self.pal.slots();
        menu::remember_colors(dark.then(|| self.menu_colors()));
        platform::set_dark_title_bar(self.hwnd, dark);
        menu::set_preferred_app_mode(dark);
        unsafe {
            let _ = DrawMenuBar(self.hwnd);
        }
        self.invalidate();
    }

    /// Colours of the custom-drawn menu bar in the dark theme.
    pub fn menu_colors(&self) -> menu::MenuColors {
        menu::MenuColors { bg: self.pal.chrome_bg, hover: self.pal.button_hover, fg: self.pal.fg, disabled: self.pal.muted }
    }

    pub fn rebuild_fonts(&mut self) {
        self.fonts = make_fonts(&self.dw, &self.settings, self.zoom, self.ui_scale());
        self.font_gen += 1;
        self.view.clear();
        self.preview.invalidate();
        self.invalidate();
    }

    pub fn rebuild_menu(&mut self) {
        let m = menu::build_menu_bar(&self.keymap);
        let old = self.menu;
        unsafe {
            let _ = SetMenu(self.hwnd, Some(m));
            if !old.is_invalid() {
                let _ = DestroyMenu(old);
            }
            let _ = DrawMenuBar(self.hwnd);
        }
        self.menu = m;
    }

    /// Applies (re)loaded settings.
    pub fn apply_settings(&mut self, s: Settings) {
        let fonts_changed = s.font_family != self.settings.font_family || s.font_size != self.settings.font_size || s.follow_text_size != self.settings.follow_text_size;
        let theme_changed = s.theme != self.settings.theme;
        let keys_changed = s.shortcuts != self.settings.shortcuts;
        let renderer_changed = s.renderer != self.settings.renderer;
        self.settings = s;
        self.closed.limit = if self.settings.remember_closed_tabs { self.settings.closed_tab_history } else { 0 };
        let evicted = self.closed.trim();
        self.drop_closed(evicted);
        for d in self.docs.iter_mut() {
            let (spaces, size) = d.indent.unwrap_or((self.settings.insert_spaces, self.settings.tab_width));
            d.editor.tab_width = size;
            d.editor.insert_spaces = spaces;
            d.editor.auto_indent = self.settings.auto_indent;
        }
        if keys_changed {
            let (km, errors) = Keymap::build(&self.settings.shortcuts);
            self.keymap = km;
            self.settings_errors.extend(errors);
            self.rebuild_menu();
        }
        if theme_changed {
            self.apply_theme();
        }
        if fonts_changed {
            self.rebuild_fonts();
        }
        if renderer_changed && std::env::var_os("LIGHTPAD_RENDERER").is_none() {
            self.surface = if self.settings.renderer == crate::config::Renderer::Direct2D { Surface::new_d2d().unwrap_or_else(|_| Surface::new_gdi()) } else { Surface::new_gdi() };
        }
        if !self.settings.caret_blink {
            self.stop_blink();
        }
        self.view.clear();
        self.invalidate();
    }

    pub fn report_settings_errors(&mut self) {
        if self.settings_errors.is_empty() {
            return;
        }
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_APP_SETTINGS_ERRORS, WPARAM(0), LPARAM(0));
        }
    }

    /// The pending settings report (see [`WM_APP_SETTINGS_ERRORS`]), clearing it.
    pub fn take_settings_report(&mut self) -> Option<String> {
        if self.settings_errors.is_empty() {
            return None;
        }
        let msg = format!("Some settings could not be applied:\n\n{}", self.settings_errors.join("\n"));
        self.settings_errors.clear();
        Some(msg)
    }

    // ------------------------------------------------------------------ documents

    fn configure(&self, d: &mut Document) {
        let (spaces, size) = d.indent.unwrap_or((self.settings.insert_spaces, self.settings.tab_width));
        d.editor.tab_width = size;
        d.editor.insert_spaces = spaces;
        d.editor.auto_indent = self.settings.auto_indent;
    }

    /// Sets the active document's indentation (`None`: back to the settings). Format
    /// Document, Reindent, Tab, auto-indent and how tabs are shown follow it.
    pub fn set_indent(&mut self, choice: Option<(bool, usize)>) {
        let d = self.docs.current_mut();
        d.indent = choice;
        let (spaces, size) = choice.unwrap_or((self.settings.insert_spaces, self.settings.tab_width));
        d.editor.tab_width = size;
        d.editor.insert_spaces = spaces;
        self.view.clear();
        self.row_memo = None;
        self.set_status(format!("Indentation: {} {size}{}", if spaces { "spaces," } else { "tabs, size" }, if choice.is_none() { " (from settings)" } else { "" }));
        self.schedule_checkpoint();
    }

    pub fn ensure_highlighter(&mut self, idx: usize) {
        let Some(d) = self.docs.get(idx) else { return };
        if !d.loaded {
            return;
        }
        let lang = self.doc_lang(idx);
        let id = d.id;
        self.hl.entry(id).and_modify(|h| h.set_lang(lang)).or_insert_with(|| Highlighter::new(lang));
    }

    /// Language of a document: the locked choice, else detected from name and content.
    pub fn doc_lang(&self, idx: usize) -> Lang {
        let d = &self.docs.as_slice()[idx];
        if let Some(l) = d.language.as_deref().and_then(Lang::from_id) {
            return l;
        }
        let name = d.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let head: String = d.editor.rope.slice(..d.editor.len_chars().min(4096)).to_string();
        Lang::detect(name.as_deref(), &head)
    }

    pub fn current_lang(&self) -> Lang {
        self.hl.get(&self.doc().id).map(|h| h.lang).unwrap_or(Lang::Plain)
    }

    pub fn new_tab(&mut self) -> usize {
        let used: Vec<u32> = self.docs.iter().filter(|d| d.path.is_none()).map(|d| d.untitled).collect();
        let n = logic::next_untitled(&used);
        let id = self.new_doc_id();
        let mut d = Document::new_untitled(id, n, self.settings.default_encoding, self.settings.default_line_ending);
        d.word_wrap = self.settings.word_wrap;
        self.configure(&mut d);
        let at = if self.docs.is_empty() { None } else { Some(self.docs.active() + 1) };
        let i = self.docs.insert(d, at);
        self.ensure_highlighter(i);
        self.on_tab_changed();
        i
    }

    /// Ensures the active document is loaded (restored tabs load lazily).
    pub fn ensure_loaded(&mut self, idx: usize) {
        let Some(d) = self.docs.get(idx) else { return };
        if d.loaded {
            return;
        }
        let id = d.id;
        let has_rec = d.has_recovery;
        let rope = if has_rec { RecoveryStore::open(&self.data_dir.join("recovery")).ok().and_then(|s| s.load(id)) } else { None };
        let (tw, sp, ai) = (self.settings.tab_width, self.settings.insert_spaces, self.settings.auto_indent);
        let d = self.docs.get_mut(idx).unwrap();
        let r = d.finish_restore(rope);
        let (sp, tw) = d.indent.unwrap_or((sp, tw));
        d.editor.tab_width = tw;
        d.editor.insert_spaces = sp;
        d.editor.auto_indent = ai;
        if let Err(e) = r {
            self.set_status(e);
        }
        self.ensure_highlighter(idx);
    }

    pub fn activate(&mut self, i: usize) {
        if i >= self.docs.len() {
            return;
        }
        self.docs.set_active(i);
        self.ensure_loaded(i);
        self.on_tab_changed();
    }

    pub fn on_tab_changed(&mut self) {
        self.goal_cols = None;
        self.find.matches_valid = false;
        self.preview.invalidate();
        self.update_title();
        self.schedule_checkpoint();
        self.invalidate();
    }

    pub fn update_title(&mut self) {
        if self.docs.is_empty() {
            return;
        }
        let d = self.doc();
        let t = logic::window_title(&d.title(), d.path.as_deref(), d.is_dirty());
        let w = platform::wide(&t);
        unsafe {
            let _ = SetWindowTextW(self.hwnd, windows::core::PCWSTR(w.as_ptr()));
        }
    }

    pub fn find_open(&self, path: &Path) -> Option<usize> {
        let key = canonical_key(path);
        self.docs.position(|d| d.path.as_ref().is_some_and(|p| canonical_key(p) == key))
    }

    /// Opens files (or activates them when already open). Returns how many opened.
    pub fn open_paths(&mut self, paths: &[PathBuf]) -> usize {
        let mut n = 0;
        for p in paths {
            if self.open_path(p, None) {
                n += 1;
            }
        }
        n
    }

    pub fn open_path(&mut self, path: &Path, forced: Option<Encoding>) -> bool {
        if let Some(i) = self.find_open(path) {
            self.activate(i);
            return true;
        }
        if path.is_dir() {
            platform::error_box(self.hwnd, &format!("{} is a folder.", path.display()));
            return false;
        }
        if let Ok(m) = std::fs::metadata(path) {
            let mb = m.len() / (1024 * 1024);
            if mb >= self.settings.large_file_warning_mb {
                let a = platform::message_box(
                    self.hwnd,
                    &format!("{} is {} MB. Opening it may use a lot of memory.\n\nOpen it anyway?", path.display(), mb),
                    "Lightpad",
                    Buttons::YesNo,
                    Icon::Warning,
                );
                if a != Answer::Yes {
                    return false;
                }
            }
        }
        let id = self.new_doc_id();
        match Document::open(id, path, forced, self.settings.default_line_ending) {
            Ok(mut d) => {
                d.word_wrap = self.settings.word_wrap;
                let i = self.insert_opened(d);
                // A Markdown file opens with its preview. (Restored tabs keep their own state.)
                if self.doc_lang(i) == Lang::Markdown {
                    self.docs.get_mut(i).unwrap().preview = true;
                    self.preview.invalidate();
                    self.schedule_checkpoint();
                    self.invalidate();
                }
                true
            }
            Err(e) => {
                platform::error_box(self.hwnd, &format!("Cannot open {}:\n{e}", path.display()));
                false
            }
        }
    }

    /// Adds an opened document after the active tab, or in place of an empty, unmodified
    /// untitled tab, and activates it.
    pub fn insert_opened(&mut self, mut d: Document) -> usize {
        self.configure(&mut d);
        let replace = !self.docs.is_empty() && {
            let c = self.doc();
            c.path.is_none() && c.loaded && c.editor.len_chars() == 0 && !c.editor.can_undo()
        };
        let i = if replace {
            let a = self.docs.active();
            let old = std::mem::replace(self.docs.get_mut(a).unwrap(), d);
            self.hl.remove(&old.id);
            a
        } else {
            let at = if self.docs.is_empty() { None } else { Some(self.docs.active() + 1) };
            self.docs.insert(d, at)
        };
        self.ensure_highlighter(i);
        self.on_tab_changed();
        i
    }

    /// Saves the document at `idx`; `save_as` always asks for a path. Returns false if cancelled
    /// or failed.
    pub fn save_doc(&mut self, idx: usize, save_as: bool) -> bool {
        self.ensure_loaded(idx);
        let hwnd = self.hwnd;
        let (path, title, dir) = {
            let d = &self.docs.as_slice()[idx];
            (d.path.clone(), d.title(), d.path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)))
        };
        let target = if save_as || path.is_none() {
            let suggested = if path.is_some() { title.clone() } else { format!("{title}.txt") };
            match platform::save_file_dialog(hwnd, &suggested, dir.as_deref()) {
                Some(p) => p,
                None => return false,
            }
        } else {
            path.clone().unwrap()
        };
        // Warn about characters the encoding cannot represent.
        let enc = self.docs.as_slice()[idx].encoding;
        if let Some((pos, ch)) = first_unencodable(&self.docs.as_slice()[idx].editor.rope, enc) {
            let line = self.docs.as_slice()[idx].editor.line_of(pos) + 1;
            let a = platform::message_box(
                hwnd,
                &format!(
                    "The character '{ch}' (U+{:04X}) on line {line} cannot be saved in {}.\n\nYes: save as UTF-8 instead\nNo: save anyway (unsupported characters become '?')",
                    ch as u32,
                    enc.name()
                ),
                "Lightpad",
                Buttons::YesNoCancel,
                Icon::Warning,
            );
            match a {
                Answer::Yes => self.docs.get_mut(idx).unwrap().encoding = Encoding::Utf8,
                Answer::No => {}
                _ => return false,
            }
        }
        // Warn before overwriting a file that changed on disk.
        if !save_as && path.as_deref() == Some(target.as_path()) {
            let d = &self.docs.as_slice()[idx];
            if d.disk_state() == DiskState::Modified {
                let a = platform::message_box(
                    hwnd,
                    &format!("{} has been changed by another program since it was opened.\n\nOverwrite it?", target.display()),
                    "Lightpad",
                    Buttons::YesNo,
                    Icon::Warning,
                );
                if a != Answer::Yes {
                    return false;
                }
            }
        }
        let r = self.docs.get_mut(idx).unwrap().save_to(&target);
        match r {
            Err(e) => {
                platform::error_box(hwnd, &format!("Cannot save {}:\n{e}", target.display()));
                false
            }
            Ok(()) => {
                let d = &self.docs.as_slice()[idx];
                let id = d.id;
                if d.has_recovery {
                    self.docs.get_mut(idx).unwrap().has_recovery = false;
                    if let Some(p) = &self.persister {
                        p.send(PersistMsg::Remove { doc: id });
                    }
                }
                if self.docs.as_slice()[idx].language.is_none() {
                    self.ensure_highlighter(idx);
                }
                let is_settings = canonical_key(&target) == canonical_key(&self.settings_path);
                self.set_status(format!("Saved {}", target.display()));
                self.update_title();
                self.schedule_checkpoint();
                if is_settings {
                    let loaded = Settings::load(&self.settings_path);
                    // Unknown keys are ignored; say so where keyboard users see it too.
                    let text = self.docs.as_slice()[idx].editor.rope.to_string();
                    let unknown: Vec<String> = crate::config::unknown_keys(&text).into_iter().map(|k| format!("\"{}\"", k.2)).collect();
                    if !unknown.is_empty() {
                        self.set_status(format!("Saved {}. Unknown settings ignored: {}", target.display(), unknown.join(", ")));
                    }
                    self.settings_errors.extend(loaded.errors);
                    self.apply_settings(loaded.settings);
                    self.report_settings_errors();
                }
                true
            }
        }
    }

    /// Closes the tab at `idx`. A tab with unsaved changes asks first (Save, Don't Save,
    /// Cancel); unsaved content not saved still goes to the closed-tab history. Returns false if
    /// cancelled.
    pub fn close_tab(&mut self, idx: usize) -> bool {
        if idx >= self.docs.len() {
            return false;
        }
        let dirty = self.docs.as_slice()[idx].is_dirty();
        if dirty {
            let title = self.docs.as_slice()[idx].title();
            let a = platform::message_box(self.hwnd, &format!("Save changes to {title}?"), "Lightpad", Buttons::YesNoCancel, Icon::Question);
            match a {
                Answer::Yes => {
                    if !self.save_doc(idx, false) {
                        return false;
                    }
                }
                Answer::No => {}
                _ => return false,
            }
        }
        self.checkpoint_doc(idx, true);
        let d = self.docs.remove(idx);
        self.hl.remove(&d.id);
        let empty_untitled = d.path.is_none() && d.loaded && d.editor.len_chars() == 0;
        if !empty_untitled && self.closed.limit > 0 {
            let content = if d.loaded && d.is_dirty() { Some(d.editor.rope.clone()) } else { None };
            let mut meta = d.meta();
            meta.has_recovery = d.has_recovery || (d.loaded && d.is_dirty());
            let evicted = self.closed.push(ClosedTab { meta, content });
            self.drop_closed(evicted);
        } else if d.has_recovery
            && let Some(p) = &self.persister
        {
            p.send(PersistMsg::Remove { doc: d.id });
        }
        if self.compare.as_ref().is_some_and(|c| c.involves(d.id)) {
            // Keep the comparison (it holds snapshots); refresh will skip the closed doc.
        }
        if self.docs.is_empty() {
            self.new_tab();
        } else {
            let a = self.docs.active();
            self.activate(a);
        }
        self.schedule_checkpoint();
        true
    }

    fn drop_closed(&mut self, evicted: Vec<ClosedTab>) {
        for t in evicted {
            if t.meta.has_recovery
                && let Some(p) = &self.persister
            {
                p.send(PersistMsg::Remove { doc: t.meta.doc_id });
            }
        }
    }

    pub fn reopen_closed(&mut self) {
        let Some(t) = self.closed.pop() else {
            self.set_status("No closed tabs to reopen.");
            return;
        };
        if let Some(p) = t.meta.path.as_ref().map(PathBuf::from)
            && t.content.is_none()
            && !t.meta.dirty
            && let Some(i) = self.find_open(&p)
        {
            self.activate(i);
            return;
        }
        let mut d = Document::from_meta_lazy(t.meta.clone(), self.settings.default_encoding, self.settings.default_line_ending);
        self.configure(&mut d);
        let at = Some(self.docs.active() + 1);
        let i = self.docs.insert(d, at);
        if let Some(rope) = t.content {
            let d = self.docs.get_mut(i).unwrap();
            let r = d.finish_restore(Some(rope));
            if let Err(e) = r {
                self.set_status(e);
            }
            self.ensure_highlighter(i);
        }
        self.activate(i);
    }

    // ------------------------------------------------------------------ session

    /// Restores the session (called right after the first paint).
    pub fn restore_session(&mut self, loaded: LoadedSession, files: &[PathBuf]) {
        let LoadedSession { data, crashed, rebuilt, orphans } = loaded;
        self.crashed_previously = crashed;
        self.next_doc_id = self.next_doc_id.max(data.next_doc_id).max(1);
        let all_ids = data.tabs.iter().chain(data.closed.iter()).map(|t| t.doc_id).chain(orphans.iter().copied()).max().unwrap_or(0);
        self.next_doc_id = self.next_doc_id.max(all_ids + 1);
        let mut restore = match self.settings.restore_session {
            RestoreMode::Always => true,
            RestoreMode::Never => false,
            RestoreMode::Ask => {
                if data.tabs.is_empty() {
                    false
                } else {
                    platform::message_box(self.hwnd, &format!("Restore the previous session ({} tabs)?", data.tabs.len()), "Lightpad", Buttons::YesNo, Icon::Question)
                        == Answer::Yes
                }
            }
        };
        // After a crash, unsaved work is always restored.
        if crashed && data.tabs.iter().any(|t| t.dirty) {
            restore = true;
        }
        for m in data.closed.iter().cloned() {
            let evicted = self.closed.push(ClosedTab { meta: m, content: None });
            self.drop_closed(evicted);
        }
        if restore {
            for m in data.tabs.iter().cloned() {
                let mut d = Document::from_meta_lazy(m, self.settings.default_encoding, self.settings.default_line_ending);
                self.configure(&mut d);
                self.docs.push(d);
            }
        } else {
            // Declined sessions go to the closed-tab history.
            for m in data.tabs.iter().cloned() {
                if m.path.is_some() || m.has_recovery {
                    let evicted = self.closed.push(ClosedTab { meta: m, content: None });
                    self.drop_closed(evicted);
                } else if let Some(p) = &self.persister {
                    p.send(PersistMsg::Remove { doc: m.doc_id });
                }
            }
        }
        // Orphan snapshots (no session entry) are recovered as untitled tabs.
        for doc in orphans {
            let meta = TabMeta { doc_id: doc, untitled: 0, dirty: true, has_recovery: true, ..Default::default() };
            let mut d = Document::from_meta_lazy(meta, self.settings.default_encoding, self.settings.default_line_ending);
            let used: Vec<u32> = self.docs.iter().filter(|d| d.path.is_none()).map(|d| d.untitled).collect();
            d.untitled = logic::next_untitled(&used);
            self.configure(&mut d);
            self.docs.push(d);
        }
        if !self.docs.is_empty() {
            let a = if restore { data.active.min(self.docs.len() - 1) } else { self.docs.len() - 1 };
            self.docs.set_active(a);
            self.ensure_loaded(a);
            self.ensure_highlighter(a);
        }
        let opened = self.open_paths(files);
        if self.docs.is_empty() || (opened == 0 && !restore && self.settings.startup_new_tab && files.is_empty() && self.docs.is_empty()) {
            self.new_tab();
        }
        if rebuilt {
            self.set_status("The session database could not be used (damaged, or written by another version) and has been rebuilt; the old file was kept next to it.");
        } else if crashed {
            self.set_status("Lightpad did not close properly last time; your tabs were recovered.");
        }
        self.restored = true;
        self.on_tab_changed();
    }

    pub fn session_data(&self) -> SessionData {
        let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let window = unsafe { GetWindowPlacement(self.hwnd, &mut wp) }.ok().map(|_| {
            let r = wp.rcNormalPosition;
            WindowPlacement { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, maximized: wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 }
        });
        SessionData { tabs: self.docs.iter().map(|d| d.meta()).collect(), active: self.docs.active(), window, closed: self.closed.metas(), next_doc_id: self.next_doc_id }
    }

    pub fn schedule_checkpoint(&mut self) {
        if !self.restored {
            return;
        }
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_CHECKPOINT, self.settings.autosave_interval_ms, None);
        }
    }

    /// Sends the document's pending changes to the persistence thread.
    pub fn checkpoint_doc(&mut self, idx: usize, force: bool) {
        let Some(p) = &self.persister else { return };
        let Some(d) = self.docs.get_mut(idx) else { return };
        if !d.loaded {
            return;
        }
        let changed = d.editor.version != d.checkpoint_version;
        if !changed && !force {
            return;
        }
        let ops = d.editor.take_journal();
        let replaced = d.editor.take_snapshot_needed();
        d.checkpoint_version = d.editor.version;
        if d.needs_recovery() {
            let first = !d.has_recovery || replaced;
            if changed || first {
                p.send(PersistMsg::Checkpoint { doc: d.id, rope: d.editor.rope.clone(), ops, force_snapshot: first });
            }
            d.has_recovery = true;
        } else if d.has_recovery {
            p.send(PersistMsg::Remove { doc: d.id });
            d.has_recovery = false;
        }
    }

    /// Checkpoints every document and saves the session metadata.
    pub fn checkpoint_all(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CHECKPOINT);
        }
        for i in 0..self.docs.len() {
            self.checkpoint_doc(i, false);
        }
        // Remember the view state of the active tab.
        let data = self.session_data();
        save_window_file(&self.data_dir, data.window);
        if let Some(p) = &self.persister {
            p.send(PersistMsg::Session(Box::new(data)));
        }
    }

    pub fn handle_persist_events(&mut self) {
        let Some(rx) = &self.persist_rx else { return };
        let events: Vec<PersistEvent> = rx.try_iter().collect();
        for e in events {
            match e {
                PersistEvent::Error(msg) => self.set_status(msg),
                PersistEvent::Checkpointed { micros, .. } => self.last_checkpoint_us = micros,
            }
        }
    }

    /// Clean shutdown: final checkpoint, session save, clear the running flag.
    pub fn shutdown(&mut self) {
        self.checkpoint_all();
        if let Some(p) = self.persister.take() {
            p.shutdown(true);
        }
    }

    /// Called when the window regains focus: detects external changes and deletions.
    pub fn check_external_changes(&mut self) {
        for i in 0..self.docs.len() {
            let d = &self.docs.as_slice()[i];
            if !d.loaded || d.path.is_none() {
                continue;
            }
            let st = d.disk_state();
            if st == DiskState::Same || st == d.disk_notified {
                continue;
            }
            let path = d.path.clone().unwrap();
            let dirty = d.is_dirty();
            self.docs.get_mut(i).unwrap().disk_notified = st;
            match st {
                DiskState::Modified => {
                    let q = if dirty {
                        format!("{} has been changed by another program.\n\nReload it and lose your unsaved changes?", path.display())
                    } else {
                        format!("{} has been changed by another program.\n\nReload it?", path.display())
                    };
                    if platform::message_box(self.hwnd, &q, "Lightpad", Buttons::YesNo, Icon::Question) == Answer::Yes {
                        self.reload(i, None);
                    }
                }
                DiskState::Deleted => {
                    let q = format!("{} has been deleted or moved.\n\nKeep it open in the editor?", path.display());
                    if platform::message_box(self.hwnd, &q, "Lightpad", Buttons::YesNo, Icon::Question) == Answer::Yes {
                        // Keep: the content now differs from disk, so it is kept as unsaved.
                        let d = self.docs.get_mut(i).unwrap();
                        d.recovered = true;
                        self.schedule_checkpoint();
                    } else {
                        let d = self.docs.get_mut(i).unwrap();
                        d.recovered = false;
                        d.saved_state = d.editor.state_id();
                        self.close_tab(i);
                        return self.check_external_changes();
                    }
                }
                DiskState::Same => {}
            }
        }
        self.update_title();
        self.invalidate();
    }

    pub fn reload(&mut self, idx: usize, forced: Option<Encoding>) {
        let Some(path) = self.docs.get(idx).and_then(|d| d.path.clone()) else { return };
        let sels = self.docs.as_slice()[idx].editor.selections().to_vec();
        let r = self.docs.get_mut(idx).unwrap().load_from(&path, forced);
        match r {
            Ok(()) => {
                let d = self.docs.get_mut(idx).unwrap();
                let len = d.editor.len_chars();
                d.editor.set_selections(sels.into_iter().map(|s| Selection::new(s.anchor.min(len), s.head.min(len))).collect());
                if let Some(h) = self.hl.get_mut(&d.id) {
                    h.invalidate_from(0);
                }
                self.set_status(format!("Reloaded {}", path.display()));
                self.after_edit();
            }
            Err(e) => platform::error_box(self.hwnd, &format!("Cannot reload {}:\n{e}", path.display())),
        }
    }

    // ------------------------------------------------------------------ edits

    /// Bookkeeping after any change to the active document.
    pub fn after_edit(&mut self) {
        let idx = self.docs.active();
        let id = self.doc().id;
        let line = self.doc_mut().editor.take_dirty_line();
        if let (Some(h), Some(l)) = (self.hl.get_mut(&id), line) {
            h.invalidate_from(l);
        }
        // Language detection after pasting into an empty untitled tab.
        let d = self.doc();
        if d.path.is_none() && d.language.is_none() && self.hl.get(&id).is_some_and(|h| h.lang == Lang::Plain) && d.editor.len_chars() > 0 {
            self.ensure_highlighter(idx);
        }
        self.find.matches_valid = false;
        self.preview.invalidate();
        self.ensure_caret_visible();
        self.reset_blink();
        self.update_title();
        self.schedule_checkpoint();
        self.invalidate();
    }

    /// After caret movement without content change.
    pub fn after_move(&mut self) {
        self.ensure_caret_visible();
        self.reset_blink();
        self.schedule_checkpoint();
        self.invalidate();
    }

    pub fn reset_blink(&mut self) {
        self.last_input = Instant::now();
        self.caret_on = true;
        // Windows can turn caret blinking off (Settings > Accessibility > Text cursor).
        let Some(ms) = self.a11y.caret_blink_ms else { return };
        if self.settings.caret_blink && self.focused && !self.blinking {
            self.blinking = true;
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_BLINK, ms.max(BLINK_MS / 4), None);
            }
        }
    }

    /// The UI text scale (Windows "Text size"), applied to the tab bar, find bar, status bar
    /// and shortcuts editor. The editor and preview have their own font size and zoom.
    pub fn ui_scale(&self) -> f32 {
        self.a11y.text_scale
    }

    /// Caret width in DIPs (Windows "Text cursor thickness").
    pub fn caret_width(&self) -> f32 {
        self.a11y.caret_width as f32
    }

    /// Applies Windows accessibility settings: contrast theme, caret and text size.
    /// How much the Windows text size enlarges document text (editor and preview).
    pub fn content_scale(&self) -> f32 {
        if self.settings.follow_text_size { self.ui_scale() } else { 1.0 }
    }

    pub fn set_a11y_settings(&mut self, s: platform::A11ySettings) {
        if s == self.a11y {
            return;
        }
        let rescale = s.text_scale != self.a11y.text_scale;
        self.a11y = s;
        self.apply_theme();
        if rescale {
            self.rebuild_fonts();
            self.layout_geom();
        }
        self.stop_blink();
        self.reset_blink();
        self.invalidate();
    }

    /// Reads the Windows accessibility settings again (on start and when they change).
    pub fn refresh_system_settings(&mut self) {
        // Tests set these explicitly, so results do not depend on the machine's settings.
        if cfg!(feature = "testkit") {
            return;
        }
        self.set_a11y_settings(platform::a11y_settings());
    }

    pub fn stop_blink(&mut self) {
        self.blinking = false;
        self.caret_on = true;
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_BLINK);
        }
    }

    pub fn on_blink(&mut self) {
        if self.last_input.elapsed().as_millis() > BLINK_STOP_MS || !self.focused {
            self.stop_blink();
            self.repaint_carets();
            return;
        }
        self.caret_on = !self.caret_on;
        self.repaint_carets();
    }

    /// Repaints only the caret areas (GDI) or the frame (Direct2D).
    pub fn repaint_carets(&mut self) {
        if self.surface.is_d2d() {
            self.invalidate();
            return;
        }
        for r in &self.caret_rects {
            let rc = RECT {
                left: (r.l * self.scale).floor() as i32 - 1,
                top: (r.t * self.scale).floor() as i32,
                right: (r.r * self.scale).ceil() as i32 + 1,
                bottom: (r.b * self.scale).ceil() as i32,
            };
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), Some(&rc), false);
            }
        }
    }

    // ------------------------------------------------------------------ commands

    pub fn exec(&mut self, c: Command) {
        use Command::*;
        if self.docs.is_empty() {
            self.new_tab();
        }
        let a = self.docs.active();
        self.ensure_loaded(a);
        // Any other command closes the shortcuts editor (F1 toggles it).
        if self.keys.is_some() && c != ShowShortcuts {
            self.close_shortcuts();
        }
        // Editing commands seal typing groups and reset vertical goals.
        self.goal_cols = None;
        match c {
            NewTab => {
                self.new_tab();
            }
            Open => {
                let dir = self.doc().path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf));
                let files = platform::open_files_dialog(self.hwnd, dir.as_deref());
                self.open_paths(&files);
            }
            Save => {
                self.save_doc(a, false);
            }
            SaveAs => {
                self.save_doc(a, true);
            }
            SaveAll => {
                for i in 0..self.docs.len() {
                    if self.docs.as_slice()[i].is_dirty() {
                        self.activate(i);
                        if !self.save_doc(i, false) {
                            break;
                        }
                    }
                }
            }
            Reload => {
                if self.doc().path.is_some() {
                    if self.doc().is_dirty()
                        && platform::message_box(self.hwnd, "Discard your unsaved changes and reload the file?", "Lightpad", Buttons::YesNo, Icon::Question) != Answer::Yes
                    {
                        return;
                    }
                    self.reload(a, None);
                }
            }
            ReopenUtf8 | ReopenUtf16Le | ReopenUtf16Be | ReopenAnsi => {
                let enc = match c {
                    ReopenUtf8 => Encoding::Utf8,
                    ReopenUtf16Le => Encoding::Utf16Le,
                    ReopenUtf16Be => Encoding::Utf16Be,
                    _ => Encoding::Windows1252,
                };
                if self.doc().path.is_none() {
                    self.set_status("Reopen with encoding needs a saved file.");
                    return;
                }
                if self.doc().is_dirty()
                    && platform::message_box(self.hwnd, "Discard your unsaved changes and reopen the file?", "Lightpad", Buttons::YesNo, Icon::Question) != Answer::Yes
                {
                    return;
                }
                self.reload(a, Some(enc));
            }
            CloseTab => {
                self.close_tab(a);
            }
            CloseOthers => {
                let keep = self.doc().id;
                let mut i = 0;
                while i < self.docs.len() {
                    if self.docs.as_slice()[i].id != keep {
                        if !self.close_tab(i) {
                            i += 1;
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            CloseAll => {
                while self.docs.len() > 1 || (self.docs.len() == 1 && !(self.doc().path.is_none() && self.doc().editor.len_chars() == 0)) {
                    let n = self.docs.len();
                    if !self.close_tab(0) || (self.docs.len() == n && n == 1) {
                        break;
                    }
                }
            }
            ReopenClosed => self.reopen_closed(),
            Exit => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            NextTab | PrevTab => {
                let i = self.docs.cycle(c == NextTab);
                self.activate(i);
            }
            CopyPath => {
                if let Some(p) = self.doc().path.as_ref().map(|p| p.display().to_string()) {
                    let ok = platform::clipboard_set(self.hwnd, &p);
                    self.set_status(if ok { "Path copied." } else { platform::CLIPBOARD_BUSY });
                }
            }
            OpenFolder => {
                if let Some(p) = self.doc().path.clone() {
                    platform::reveal_in_explorer(&p);
                }
            }
            Undo => {
                if self.doc_mut().editor.undo() {
                    self.after_edit();
                }
            }
            Redo => {
                if self.doc_mut().editor.redo() {
                    self.after_edit();
                }
            }
            Cut | Copy => self.copy(c == Cut),
            Paste => self.paste(),
            SelectAll => {
                self.doc_mut().editor.select_all();
                self.after_move();
            }
            SelectLine => {
                self.doc_mut().editor.select_line();
                self.after_move();
            }
            DuplicateLine => self.edit_op(|e| e.duplicate_lines()),
            DeleteLine => self.edit_op(|e| e.delete_lines()),
            MoveLineUp => self.edit_op(|e| e.move_lines(-1)),
            MoveLineDown => self.edit_op(|e| e.move_lines(1)),
            JoinLines => self.edit_op(|e| e.join_lines()),
            Indent => self.edit_op(|e| e.indent_lines()),
            Unindent => self.edit_op(|e| e.unindent_lines()),
            AddCaretAbove => {
                self.doc_mut().editor.add_caret_vertical(-1);
                self.after_move();
            }
            AddCaretBelow => {
                self.doc_mut().editor.add_caret_vertical(1);
                self.after_move();
            }
            UpperCase => self.edit_op(|e| e.convert_case(CaseKind::Upper)),
            LowerCase => self.edit_op(|e| e.convert_case(CaseKind::Lower)),
            TitleCase => self.edit_op(|e| e.convert_case(CaseKind::Title)),
            TrimTrailing => self.edit_op(|e| e.trim_trailing_whitespace()),
            TabsToSpaces => self.edit_op(|e| e.tabs_to_spaces()),
            SpacesToTabs => self.edit_op(|e| e.spaces_to_tabs()),
            InsertDateTime => {
                if self.compare.is_some() {
                    self.compare_refresh();
                    return;
                }
                let t = logic::datetime_text(platform::local_time());
                self.edit_op(move |e| e.insert(&t));
            }
            FormatDocument => self.start_format(work::FormatKind::Format),
            Minify => self.start_format(work::FormatKind::Minify),
            Reindent => self.start_format(work::FormatKind::Reindent),
            ConvertJson | ConvertYaml | ConvertXml | ConvertCsv | ConvertTsv | ConvertToml => self.start_convert(c),
            EolCrlf | EolLf | EolCr => {
                let le = match c {
                    EolCrlf => LineEnding::CrLf,
                    EolLf => LineEnding::Lf,
                    _ => LineEnding::Cr,
                };
                self.doc_mut().line_ending = le;
                let s = le.as_str();
                self.edit_op(move |e| e.convert_line_endings(s));
                self.set_status(format!("Line endings converted to {}", le.name()));
            }
            EncUtf8 | EncUtf8Bom | EncUtf16Le | EncUtf16Be | EncAnsi => {
                let enc = match c {
                    EncUtf8 => Encoding::Utf8,
                    EncUtf8Bom => Encoding::Utf8Bom,
                    EncUtf16Le => Encoding::Utf16LeBom,
                    EncUtf16Be => Encoding::Utf16BeBom,
                    _ => Encoding::Windows1252,
                };
                let d = self.doc_mut();
                if d.encoding != enc {
                    d.encoding = enc;
                    // Changing the encoding is a modification of the file.
                    if d.path.is_some() {
                        d.recovered = true;
                    }
                    self.set_status(format!("Encoding set to {} (applies when saving)", enc.name()));
                    self.update_title();
                    self.schedule_checkpoint();
                }
            }
            Find | Replace | FindInTabs => self.open_find(c),
            FindNext => self.find_next(true),
            FindPrev => self.find_next(false),
            GoToLine => self.open_goto(),
            WordWrap => {
                let d = self.doc_mut();
                d.word_wrap = !d.word_wrap;
                d.view.scroll_x = 0.0;
                self.view.clear();
                self.after_move();
            }
            LineNumbers => {
                self.settings.line_numbers = !self.settings.line_numbers;
                self.invalidate();
            }
            HighlightLine => {
                self.settings.highlight_current_line = !self.settings.highlight_current_line;
                self.invalidate();
            }
            StatusBar => {
                self.settings.show_status_bar = !self.settings.show_status_bar;
                self.invalidate();
            }
            ZoomIn | ZoomOut | ZoomReset => {
                self.zoom = match c {
                    ZoomIn => (self.zoom + 1.0).min(60.0),
                    ZoomOut => (self.zoom - 1.0).max(-(self.settings.font_size - 4.0)),
                    _ => 0.0,
                };
                self.rebuild_fonts();
                self.set_status(format!("Zoom: {} pt", self.settings.font_size + self.zoom));
            }
            MarkdownPreview => self.toggle_preview(),
            ThemeLight | ThemeDark | ThemeSystem => {
                self.settings.theme = match c {
                    ThemeLight => Theme::Light,
                    ThemeDark => Theme::Dark,
                    _ => Theme::System,
                };
                self.apply_theme();
                // Remembered for the next start.
                let name = match self.settings.theme {
                    Theme::Light => "light",
                    Theme::Dark => "dark",
                    Theme::System => "system",
                };
                self.save_setting("theme", serde_json::Value::from(name));
            }
            ChooseFont => {
                if let Some((fam, size)) = platform::choose_font(self.hwnd, &self.settings.font_family, self.settings.font_size) {
                    self.settings.font_family = fam;
                    self.settings.font_size = size.clamp(6.0, 72.0);
                    self.rebuild_fonts();
                }
            }
            Compare => self.compare_prompt(),
            NextDiff => self.compare_nav(true),
            PrevDiff => self.compare_nav(false),
            CompareRefresh => self.compare_refresh(),
            CompareIgnoreWs => self.compare_toggle(true),
            CompareIgnoreCase => self.compare_toggle(false),
            CloseCompare => {
                self.compare = None;
                self.invalidate();
            }
            Settings => self.open_settings(),
            ExplorerMenu => self.toggle_explorer_menu(),
            ShowShortcuts => self.toggle_shortcuts(),
            IndentSpaces | IndentTabs => {
                let size = self.doc().editor.tab_width;
                self.set_indent(Some((c == IndentSpaces, size)));
            }
            IndentSize2 | IndentSize3 | IndentSize4 | IndentSize8 => {
                let size = match c {
                    IndentSize2 => 2,
                    IndentSize3 => 3,
                    IndentSize4 => 4,
                    _ => 8,
                };
                let spaces = self.doc().editor.insert_spaces;
                self.set_indent(Some((spaces, size)));
            }
            IndentDetect => {
                let e = &self.doc().editor;
                let lines: Vec<String> = (0..e.line_count().min(2000)).map(|l| e.rope.line(l).to_string()).collect();
                match logic::detect_indent(lines.iter().map(|s| s.as_str()), self.settings.tab_width) {
                    Some(found) => self.set_indent(Some(found)),
                    None => self.set_status("No indented lines: the indentation is unchanged."),
                }
            }
            IndentDefault => self.set_indent(None),
            About => {
                let msg = format!(
                    "Lightpad {}\n\nAn ultra-fast native text editor for Windows.\n\nCopyright © 2026 Simplest Soft.\nLicensed under the GNU Affero General Public License v3.0.\n\nData folder: {}",
                    env!("CARGO_PKG_VERSION"),
                    self.data_dir.display()
                );
                platform::message_box(self.hwnd, &msg, "About Lightpad", Buttons::Ok, Icon::Info);
            }
        }
    }

    /// Runs an editor operation on the active document as one edit.
    pub fn edit_op<F: FnOnce(&mut crate::editor::Editor)>(&mut self, f: F) {
        let v = self.doc().editor.version;
        f(&mut self.doc_mut().editor);
        if self.doc().editor.version != v {
            self.after_edit();
        } else {
            self.after_move();
        }
    }

    /// Copy (or cut) the selection, or the caret lines when nothing is selected. Cut removes
    /// the text only once it is on the clipboard.
    pub fn copy(&mut self, cut: bool) {
        let ed = &self.doc().editor;
        let whole = !ed.has_selection();
        let text = if whole { ed.caret_lines_text() } else { ed.selected_text(self.doc().line_ending.as_str()) };
        if !platform::clipboard_set(self.hwnd, &text) {
            self.set_status(platform::CLIPBOARD_BUSY);
            return;
        }
        self.copied_whole_line = whole.then_some(text);
        if cut && whole {
            self.edit_op(|e| e.delete_caret_lines());
        } else if cut {
            self.edit_op(|e| e.replace_selections(crate::editor::EditKind::Other, |_, _| String::new()));
        }
    }

    pub fn paste(&mut self) {
        let text = match platform::clipboard_read(self.hwnd) {
            Ok(Some(t)) => t,
            Ok(None) => return,
            Err(_) => {
                self.set_status(platform::CLIPBOARD_BUSY);
                return;
            }
        };
        if text.is_empty() {
            return;
        }
        let whole = self.copied_whole_line.as_deref() == Some(text.as_str());
        self.edit_op(|e| e.paste(&text, whole));
    }

    pub fn set_language(&mut self, l: Option<Lang>) {
        let i = self.docs.active();
        let d = self.doc_mut();
        d.language = l.map(|l| l.id().to_string());
        d.language_locked = l.is_some();
        self.ensure_highlighter(i);
        self.preview.invalidate();
        self.view.clear();
        self.schedule_checkpoint();
        self.invalidate();
    }

    pub fn open_settings(&mut self) {
        if !self.settings_path.exists() {
            let _ = std::fs::create_dir_all(&self.data_dir);
            if let Err(e) = crate::storage::atomic_write(&self.settings_path, crate::config::default_settings_text().as_bytes()) {
                platform::error_box(self.hwnd, &format!("Cannot create {}:\n{e}", self.settings_path.display()));
                return;
            }
        }
        let p = self.settings_path.clone();
        self.open_path(&p, None);
    }

    pub fn toggle_explorer_menu(&mut self) {
        if platform::is_packaged() {
            self.set_status("The installed package already adds \"Edit with Lightpad\" to Explorer.");
            return;
        }
        let installed = platform::context_menu_installed();
        match platform::set_context_menu(!installed, &platform::exe_path()) {
            Ok(()) => self.set_status(if installed { "\"Edit with Lightpad\" removed from Explorer." } else { "\"Edit with Lightpad\" added to Explorer (Show more options)." }),
            Err(e) => platform::error_box(self.hwnd, &e),
        }
    }

    /// Toggle-state for menu check marks.
    pub fn menu_checked(&self, id: u16) -> bool {
        use Command::*;
        if let Some(menu::MenuAction::Language(l)) = menu::action_for_id(id) {
            if self.docs.is_empty() {
                return false;
            }
            let locked = self.doc().language_locked;
            return match l {
                None => !locked,
                Some(l) => locked && self.current_lang() == l,
            };
        }
        let Some(c) = Command::from_menu_id(id) else { return false };
        if self.docs.is_empty() {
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
        if self.docs.is_empty() {
            return true;
        }
        let d = self.doc();
        match c {
            Undo => d.editor.can_undo(),
            Redo => d.editor.can_redo(),
            ReopenClosed => !self.closed.is_empty(),
            Reload | ReopenUtf8 | ReopenUtf16Le | ReopenUtf16Be | ReopenAnsi | CopyPath | OpenFolder => d.path.is_some(),
            NextDiff | PrevDiff | CompareRefresh | CloseCompare => self.compare.is_some(),
            MarkdownPreview => self.current_lang() == Lang::Markdown || d.preview,
            ExplorerMenu => !platform::is_packaged(),
            _ => true,
        }
    }
}

pub fn make_fonts(dw: &Dw, s: &Settings, zoom: f32, ui_scale: f32) -> Fonts {
    let size = default_font_size_dip((s.font_size + zoom).max(4.0)) * if s.follow_text_size { ui_scale } else { 1.0 };
    let editor = dw.text_format(&s.font_family, crate::config::FALLBACK_FONT, size, false, false).expect("text format");
    let ui = dw.text_format("Segoe UI", "Tahoma", 12.0 * ui_scale, false, false).expect("ui format");
    let ui_bold = dw.text_format("Segoe UI", "Tahoma", 12.0 * ui_scale, true, false).expect("ui format");
    let (cw, lh, base) = dw.measure(&editor);
    let line_h = (lh * 1.15).round().max(lh.ceil());
    let pad = ((line_h - lh) / 2.0).floor();
    let (ucw, ulh, ubase) = dw.measure(&ui);
    Fonts { editor, ui, ui_bold, m: Metrics { line_h, char_w: cw, baseline: base + pad }, ui_m: Metrics { line_h: ulh, char_w: ucw, baseline: ubase } }
}

/// Window placement is also kept in a small file so the window can be placed before the
/// session database is opened.
pub fn save_window_file(dir: &Path, w: Option<WindowPlacement>) {
    if let Some(w) = w
        && let Ok(json) = serde_json::to_vec(&w)
    {
        let p = dir.join("window.json");
        if std::fs::read(&p).ok().as_deref() != Some(&json[..]) {
            let _ = crate::storage::atomic_write(&p, &json);
        }
    }
}

pub fn load_window_file(dir: &Path) -> Option<WindowPlacement> {
    serde_json::from_slice(&std::fs::read(dir.join("window.json")).ok()?).ok()
}

/// Starts the persistence thread for an app (posting WM_APP_PERSIST on events).
pub fn start_persister(app: &mut App, db: SessionDb) {
    let (tx, rx) = std::sync::mpsc::channel();
    let hwnd = app.hwnd.0 as isize;
    let p = Persister::start(
        app.data_dir.clone(),
        db,
        tx,
        Box::new(move || unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_PERSIST, WPARAM(0), LPARAM(0));
        }),
    );
    app.persister = Some(p);
    app.persist_rx = Some(rx);
}
