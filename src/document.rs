//! A document: the editor plus its file identity, encoding, line ending, view state and dirty
//! tracking.

use crate::editor::{Editor, Selection};
use crate::encoding::{self, Encoding, LineEnding};
use crate::session::TabMeta;
use crate::storage::{FileStamp, atomic_write_with};
use ropey::Rope;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewState {
    /// First visible line (fractional for wrapped lines).
    pub scroll_line: f64,
    pub scroll_x: f32,
}

/// State of the file on disk compared to what we loaded or saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskState {
    Same,
    Modified,
    Deleted,
}

pub struct Document {
    pub id: u64,
    pub editor: Editor,
    pub path: Option<PathBuf>,
    /// Indentation chosen for this document (spaces, size); `None` follows the settings.
    pub indent: Option<(bool, usize)>,
    pub untitled: u32,
    pub encoding: Encoding,
    pub line_ending: LineEnding,
    pub stamp: Option<FileStamp>,
    /// Editor state id matching the file on disk (or the empty untitled state).
    pub saved_state: u64,
    pub view: ViewState,
    pub word_wrap: bool,
    /// Language id; `None` = detect automatically.
    pub language: Option<String>,
    pub language_locked: bool,
    pub preview: bool,
    /// False while a restored tab's content has not been loaded yet.
    pub loaded: bool,
    /// Metadata of a restored tab waiting to be loaded.
    pub pending: Option<TabMeta>,
    /// The recovery store holds a copy of this document.
    pub has_recovery: bool,
    /// Editor version at the last checkpoint.
    pub checkpoint_version: u64,
    /// The disk state the user was last told about (avoids repeating prompts).
    pub disk_notified: DiskState,
    /// Recovered from a crash with unsaved changes (dirty until saved).
    pub recovered: bool,
}

impl Document {
    pub fn new_untitled(id: u64, untitled: u32, encoding: Encoding, line_ending: LineEnding) -> Document {
        let editor = Editor::new();
        let saved_state = editor.state_id();
        Document {
            id,
            editor,
            path: None,
            indent: None,
            untitled,
            encoding,
            line_ending,
            stamp: None,
            saved_state,
            view: ViewState::default(),
            word_wrap: false,
            language: None,
            language_locked: false,
            preview: false,
            loaded: true,
            pending: None,
            has_recovery: false,
            checkpoint_version: 0,
            disk_notified: DiskState::Same,
            recovered: false,
        }
    }

    /// Opens a file. `default_eol` is used when the file has no line break.
    pub fn open(id: u64, path: &Path, forced: Option<Encoding>, default_eol: LineEnding) -> io::Result<Document> {
        let mut d = Document::new_untitled(id, 0, Encoding::Utf8, default_eol);
        d.load_from(path, forced)?;
        d.path = Some(path.to_path_buf());
        Ok(d)
    }

    /// (Re)loads the content from `path`, replacing the editor content.
    pub fn load_from(&mut self, path: &Path, forced: Option<Encoding>) -> io::Result<()> {
        let stamp = FileStamp::of(path);
        let dec = encoding::read_file(path, forced)?;
        if let Some(le) = encoding::detect_line_ending(&dec.rope) {
            self.line_ending = le;
        }
        self.encoding = dec.encoding;
        self.editor.reset(dec.rope);
        self.mark_saved();
        self.stamp = stamp;
        self.disk_notified = DiskState::Same;
        self.recovered = false;
        self.loaded = true;
        Ok(())
    }

    /// Records the current content as saved. The undo group is closed, so typing right after
    /// a save starts a new state (merged into the saved one, it would look unmodified).
    fn mark_saved(&mut self) {
        self.editor.seal_undo();
        self.saved_state = self.editor.state_id();
    }

    pub fn is_dirty(&self) -> bool {
        if !self.loaded {
            return self.pending.as_ref().is_some_and(|m| m.dirty);
        }
        if self.recovered {
            return true;
        }
        if self.path.is_none() {
            return self.editor.len_chars() > 0;
        }
        self.editor.state_id() != self.saved_state
    }

    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()),
            None => format!("Untitled {}", self.untitled.max(1)),
        }
    }

    /// Saves to `path` atomically with the document's encoding.
    pub fn save_to(&mut self, path: &Path) -> io::Result<()> {
        let rope = self.editor.rope.clone();
        let enc = self.encoding;
        atomic_write_with(path, |w| encoding::write_encoded(&rope, enc, w))?;
        self.path = Some(path.to_path_buf());
        self.mark_saved();
        self.stamp = FileStamp::of(path);
        self.disk_notified = DiskState::Same;
        self.recovered = false;
        Ok(())
    }

    /// Compares the file on disk with the stamp taken at load/save time.
    pub fn disk_state(&self) -> DiskState {
        let Some(path) = &self.path else { return DiskState::Same };
        match FileStamp::of(path) {
            None => DiskState::Deleted,
            Some(s) if Some(s) != self.stamp => DiskState::Modified,
            Some(_) => DiskState::Same,
        }
    }

    /// Whether the content must be kept in the recovery store.
    pub fn needs_recovery(&self) -> bool {
        self.loaded && self.is_dirty()
    }

    /// Metadata for the session database.
    pub fn meta(&self) -> TabMeta {
        if !self.loaded
            && let Some(m) = &self.pending
        {
            let mut m = m.clone();
            m.doc_id = self.id;
            return m;
        }
        TabMeta {
            doc_id: self.id,
            path: self.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
            indent: self.indent,
            untitled: self.untitled,
            encoding: Some(self.encoding),
            line_ending: Some(self.line_ending),
            dirty: self.is_dirty(),
            has_recovery: self.needs_recovery(),
            stamp: self.stamp,
            selections: self.editor.selections().to_vec(),
            primary: self.editor.primary_index(),
            scroll_line: self.view.scroll_line,
            scroll_x: self.view.scroll_x,
            word_wrap: Some(self.word_wrap),
            language: if self.language_locked { self.language.clone() } else { None },
            preview: self.preview,
        }
    }

    /// A placeholder for a restored tab whose content is loaded on first activation.
    pub fn from_meta_lazy(meta: TabMeta, default_enc: Encoding, default_eol: LineEnding) -> Document {
        let mut d = Document::new_untitled(meta.doc_id, meta.untitled, meta.encoding.unwrap_or(default_enc), meta.line_ending.unwrap_or(default_eol));
        d.path = meta.path.as_ref().map(PathBuf::from);
        d.indent = meta.indent.filter(|&(_, w)| (1..=16).contains(&w));
        d.word_wrap = meta.word_wrap.unwrap_or(false);
        d.language = meta.language.clone();
        d.language_locked = meta.language.is_some();
        d.preview = meta.preview;
        d.stamp = meta.stamp;
        d.view.scroll_line = meta.scroll_line;
        d.view.scroll_x = meta.scroll_x;
        d.has_recovery = meta.has_recovery;
        d.loaded = false;
        d.pending = Some(meta);
        d
    }

    /// Loads a restored tab: from `recovered` content when given, otherwise from its file.
    /// Returns an error message when neither is available (the tab stays empty).
    pub fn finish_restore(&mut self, recovered: Option<Rope>) -> Result<(), String> {
        let Some(meta) = self.pending.take() else { return Ok(()) };
        self.loaded = true;
        let result = match recovered {
            Some(rope) => {
                self.editor.reset(rope);
                self.mark_saved();
                // A recovered file-backed document stays modified until saved.
                self.recovered = self.path.is_some() && meta.dirty;
                self.has_recovery = true;
                Ok(())
            }
            None => self.restore_from_file(&meta),
        };
        self.restore_view_state(&meta);
        result
    }

    /// Loads a restored tab from its file; unsaved changes that were not recovered are
    /// reported.
    fn restore_from_file(&mut self, meta: &TabMeta) -> Result<(), String> {
        let Some(path) = self.path.clone() else {
            return if meta.dirty { Err(format!("The content of Untitled {} could not be recovered.", meta.untitled.max(1))) } else { Ok(()) };
        };
        if let Err(e) = self.load_from(&path, meta.encoding) {
            self.stamp = None;
            return Err(format!("Cannot open {}: {e}", path.display()));
        }
        // Keep the old stamp so a change made while closed is noticed.
        if meta.stamp.is_some() && meta.stamp != self.stamp {
            self.disk_notified = DiskState::Same;
        }
        if meta.dirty { Err(format!("The unsaved changes of {} could not be recovered.", path.display())) } else { Ok(()) }
    }

    /// The encoding, line ending and selections the tab had, and a fresh journal.
    fn restore_view_state(&mut self, meta: &TabMeta) {
        if let Some(enc) = meta.encoding {
            self.encoding = enc;
        }
        if let Some(le) = meta.line_ending {
            self.line_ending = le;
        }
        let len = self.editor.len_chars();
        let sels: Vec<Selection> = meta.selections.iter().map(|s| Selection::new(s.anchor.min(len), s.head.min(len))).collect();
        if !sels.is_empty() {
            self.editor.set_selections_with_primary(sels, meta.primary);
        }
        self.editor.clear_journal();
        self.checkpoint_version = self.editor.version;
    }
}

/// Canonical form of a path for "already open" checks: the long, case-normalised full path.
pub fn canonical_key(path: &Path) -> String {
    let full = long_path(path).unwrap_or_else(|| path.to_path_buf());
    full.to_string_lossy().replace('/', "\\").to_lowercase()
}

#[cfg(windows)]
fn long_path(path: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows::Win32::Storage::FileSystem::{GetFullPathNameW, GetLongPathNameW};
    let w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut buf = vec![0u16; 1024];
    let n = unsafe { GetFullPathNameW(windows::core::PCWSTR(w.as_ptr()), Some(&mut buf), None) } as usize;
    if n == 0 || n > buf.len() {
        return None;
    }
    let full: Vec<u16> = buf[..n].iter().copied().chain(Some(0)).collect();
    let mut out = vec![0u16; 1024];
    let m = unsafe { GetLongPathNameW(windows::core::PCWSTR(full.as_ptr()), Some(&mut out)) } as usize;
    if m == 0 || m > out.len() {
        return Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])));
    }
    Some(PathBuf::from(std::ffi::OsString::from_wide(&out[..m])))
}

#[cfg(not(windows))]
fn long_path(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}
