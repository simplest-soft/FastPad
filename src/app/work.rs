//! Background jobs (search, diff, format, convert). Each runs on its own thread and posts its
//! result back with `WM_APP_WORK`. Results carry the document version so stale ones are
//! ignored.

use super::{App, WM_APP_WORK};
use crate::convert::DataFormat;
use crate::diff::{DiffOptions, Hunk};
use crate::search::Searcher;
use crate::shortcuts::Command;
use crate::syntax::Lang;
use ropey::Rope;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatKind {
    Format,
    Minify,
    Reindent,
}

pub enum WorkResult {
    /// Find-all over a large document: char ranges.
    Matches {
        doc: u64,
        version: u64,
        query_gen: u64,
        ranges: Vec<Range<usize>>,
        truncated: bool,
    },
    Diff {
        gen_: u64,
        hunks: Vec<Hunk>,
        left: Vec<String>,
        right: Vec<String>,
        millis: f64,
    },
    Formatted {
        doc: u64,
        version: u64,
        range: Range<usize>,
        result: Result<String, String>,
    },
    Converted {
        title: String,
        result: Result<(String, Vec<String>), String>,
        lang: Lang,
    },
}

pub struct Workers {
    pub tx: Sender<WorkResult>,
    pub rx: Receiver<WorkResult>,
    pub running: usize,
}

impl Workers {
    pub fn new(tx: Sender<WorkResult>, rx: Receiver<WorkResult>) -> Self {
        Workers { tx, rx, running: 0 }
    }
}

/// Stack size of a worker thread. The parsers and writers recurse up to their nesting limits
/// (JSON and XML 512, YAML and TOML 256); the deepest input needs under 512 KiB in a release
/// build but up to 2 MiB in a debug build, the default. Windows commits stack pages only as they
/// are used, so a bigger reserve costs nothing. `tests/depth_limits.rs` checks this size.
pub const WORKER_STACK: usize = 8 << 20;

pub(crate) fn spawn<F: FnOnce() -> WorkResult + Send + 'static>(app: &mut App, f: F) {
    let tx = app.work.tx.clone();
    let hwnd = app.hwnd.0 as isize;
    app.work.running += 1;
    std::thread::Builder::new()
        .name("work".into())
        .stack_size(WORKER_STACK)
        .spawn(move || {
            let r = f();
            let _ = tx.send(r);
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_WORK, WPARAM(0), LPARAM(0));
            }
        })
        .expect("spawn worker");
}

/// Finds all matches in a rope on a worker thread.
pub fn find_all_job(rope: Rope, s: Searcher, doc: u64, version: u64, query_gen: u64, limit: usize) -> WorkResult {
    let text = rope.to_string();
    let mut ranges = Vec::new();
    let mut truncated = false;
    for m in s.regex().find_iter(&text) {
        if ranges.len() >= limit {
            truncated = true;
            break;
        }
        ranges.push(rope.byte_to_char(m.start())..rope.byte_to_char(m.end()));
    }
    WorkResult::Matches { doc, version, query_gen, ranges, truncated }
}

pub fn diff_job(left: String, right: String, opts: DiffOptions, gen_: u64) -> WorkResult {
    let t = std::time::Instant::now();
    let l: Vec<String> = split_keep(&left);
    let r: Vec<String> = split_keep(&right);
    let lr: Vec<&str> = l.iter().map(|s| s.as_str()).collect();
    let rr: Vec<&str> = r.iter().map(|s| s.as_str()).collect();
    let hunks = crate::diff::diff_lines(&lr, &rr, opts);
    WorkResult::Diff { gen_, hunks, left: l, right: r, millis: t.elapsed().as_secs_f64() * 1000.0 }
}

/// Lines without endings (a trailing line break yields a final empty line, like the editor).
pub fn split_keep(s: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            v.push(std::mem::take(&mut cur));
        } else if c == '\n' {
            v.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    v.push(cur);
    v
}

impl App {
    /// Starts Format / Minify / Reindent on the selection's lines or the whole document.
    pub fn start_format(&mut self, kind: FormatKind) {
        let lang = self.current_lang();
        let d = self.doc();
        let e = &d.editor;
        let sel = e.selections().iter().find(|s| !s.is_empty()).map(|s| (s.start(), s.end()));
        let range = super::logic::format_range(sel, &|l| e.line_start(l), &|p| e.line_of(p), e.len_chars(), &|l| e.line_full_end(l));
        let text = e.rope.slice(range.0..range.1).to_string();
        // YAML is conventionally indented by two spaces: used unless this tab has its own choice.
        let indent = if lang == Lang::Yaml && d.indent.is_none() { "  ".to_string() } else { e.indent_unit() };
        let doc = d.id;
        let version = e.version;
        let cwd: Option<PathBuf> = d.path.as_ref().and_then(|p| p.parent().map(|p| p.to_path_buf()));
        let formatters = self.settings.formatters.clone();
        let file_name = d.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        self.set_status(match kind {
            FormatKind::Format => "Formatting...",
            FormatKind::Minify => "Minifying...",
            FormatKind::Reindent => "Reindenting...",
        });
        #[cfg(feature = "testkit")]
        {
            // Run inline in tests so prompts (process answers) stay on this thread.
            let r = crate::format::format_text(lang, &text, kind, &indent, &formatters, cwd.as_deref(), file_name.as_deref());
            let _ = self.work.tx.send(WorkResult::Formatted { doc, version, range: range.0..range.1, result: r });
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_APP_WORK, WPARAM(0), LPARAM(0));
            }
            self.work.running += 1;
        }
        #[cfg(not(feature = "testkit"))]
        spawn(self, move || {
            let r = crate::format::format_text(lang, &text, kind, &indent, &formatters, cwd.as_deref(), file_name.as_deref());
            WorkResult::Formatted { doc, version, range: range.0..range.1, result: r }
        });
    }

    /// Converts the selection or document to another data format in a new tab.
    pub fn start_convert(&mut self, c: Command) {
        let to = match c {
            Command::ConvertJson => DataFormat::Json,
            Command::ConvertYaml => DataFormat::Yaml,
            Command::ConvertXml => DataFormat::Xml,
            Command::ConvertCsv => DataFormat::Csv,
            Command::ConvertTsv => DataFormat::Tsv,
            _ => DataFormat::Toml,
        };
        let lang = self.current_lang();
        let e = &self.doc().editor;
        let text = match e.selections().iter().find(|s| !s.is_empty()) {
            Some(s) => e.rope.slice(s.range()).to_string(),
            None => e.text(),
        };
        let Some(from) = crate::convert::detect_source(lang, &text) else {
            self.set_status("Cannot tell the format of the source: set the language (View > Language) to JSON, YAML, XML, CSV, TSV or TOML.");
            return;
        };
        let indent = e.indent_unit();
        let title = self.doc().title();
        self.set_status(format!("Converting {} to {}...", from.name(), to.name()));
        spawn(self, move || {
            let result = crate::convert::convert(&text, from, to, &indent);
            WorkResult::Converted { title, result, lang: to.lang() }
        });
    }

    /// Applies finished background work.
    pub fn handle_work(&mut self) {
        let results: Vec<WorkResult> = self.work.rx.try_iter().collect();
        for r in results {
            self.work.running = self.work.running.saturating_sub(1);
            match r {
                WorkResult::Matches { doc, version, query_gen, ranges, truncated } => self.apply_matches(doc, version, query_gen, ranges, truncated),
                WorkResult::Diff { gen_, hunks, left, right, millis } => self.apply_diff(gen_, hunks, left, right, millis),
                WorkResult::Formatted { doc, version, range, result } => self.apply_format(doc, version, range, result),
                WorkResult::Converted { title, result, lang } => match result {
                    Ok((text, warnings)) => {
                        let i = self.new_tab();
                        let d = self.ws.docs.get_mut(i).unwrap();
                        d.editor.insert(&text);
                        d.editor.set_caret(0);
                        d.language = Some(lang.id().to_string());
                        d.language_locked = true;
                        self.ensure_highlighter(i);
                        self.after_edit();
                        if warnings.is_empty() {
                            self.set_status(format!("Converted {title} to {}.", lang.name()));
                        } else {
                            self.set_status(format!("Converted with {} note(s): {}", warnings.len(), warnings.join("; ")));
                        }
                    }
                    Err(e) => {
                        self.set_status(format!("Conversion failed: {}", e.lines().next().unwrap_or("")));
                        crate::platform::error_box(self.hwnd, &format!("Conversion failed:\n\n{e}"));
                    }
                },
            }
        }
    }

    fn apply_format(&mut self, doc: u64, version: u64, range: Range<usize>, result: Result<String, String>) {
        let Some(i) = self.ws.docs.position(|d| d.id == doc) else { return };
        let d = &self.ws.docs.as_slice()[i];
        if d.editor.version != version {
            self.set_status("The document changed while formatting; formatting was cancelled.");
            return;
        }
        match result {
            Err(e) => {
                self.set_status(format!("Format failed: {}", e.lines().next().unwrap_or("")));
                crate::platform::error_box(self.hwnd, &e);
            }
            Ok(new_text) => {
                // Keep the line endings the text already uses.
                let eol = d.editor.first_line_ending().unwrap_or(d.line_ending.as_str());
                let applied = apply_line_changes(&mut self.ws.docs.get_mut(i).unwrap().editor, range, &new_text, eol);
                if i == self.ws.docs.active() {
                    if applied {
                        self.after_edit();
                        self.set_status("Formatted.");
                    } else {
                        self.set_status("Already formatted.");
                    }
                }
            }
        }
    }
}

/// Replaces only the changed lines of `range` with `new_text` as one undoable edit, keeping
/// the document's line endings (CRLF-safe) and remapping carets by line.
pub fn apply_line_changes(ed: &mut crate::editor::Editor, range: Range<usize>, new_text: &str, eol: &str) -> bool {
    let old_text = ed.rope.slice(range.clone()).to_string();
    let had_trailing = old_text.ends_with('\n') || old_text.ends_with('\r');
    let old_lines = split_keep(&old_text);
    let mut new_lines = split_keep(&new_text.replace("\r\n", "\n").replace('\r', "\n"));
    // Keep the original's trailing-newline state.
    let new_trailing = new_lines.last().is_some_and(|l| l.is_empty()) && new_lines.len() > 1;
    if had_trailing && !new_trailing {
        new_lines.push(String::new());
    } else if !had_trailing && new_trailing {
        new_lines.pop();
    }
    let o: Vec<&str> = old_lines.iter().map(|s| s.as_str()).collect();
    let n: Vec<&str> = new_lines.iter().map(|s| s.as_str()).collect();
    let Some((start, old_end, repl)) = super::logic::changed_lines(&o, &n) else { return false };
    let first_line = ed.line_of(range.start);
    // Char range of old lines [start, old_end) within the document, without the final break.
    let a = ed.line_start(first_line + start);
    let b = if old_end > start { ed.line_end(first_line + old_end - 1) } else { a };
    let mut text = repl.join(eol);
    let mut a2 = a;
    if old_end == start {
        // Pure insertion before line `start`.
        text.push_str(eol);
        if first_line + start >= ed.line_count() {
            a2 = ed.len_chars();
            text = format!("{eol}{}", repl.join(eol));
        }
    } else if repl.is_empty() {
        // Pure deletion: remove the lines and their breaks.
        let full_end = ed.line_full_end(first_line + old_end - 1);
        let carets: Vec<(usize, usize)> = ed.selections().iter().map(|s| (ed.line_of(s.head), ed.column(s.head))).collect();
        ed.edit(crate::editor::EditKind::Other, vec![(a..full_end, String::new())], crate::editor::After::CaretAtEnd);
        restore_carets(ed, &carets, first_line + start, first_line + old_end, 0);
        return true;
    }
    let carets: Vec<(usize, usize)> = ed.selections().iter().map(|s| (ed.line_of(s.head), ed.column(s.head))).collect();
    ed.edit(crate::editor::EditKind::Other, vec![(a2..b.max(a2), text)], crate::editor::After::CaretAtEnd);
    restore_carets(ed, &carets, first_line + start, first_line + old_end, repl.len());
    true
}

fn restore_carets(ed: &mut crate::editor::Editor, carets: &[(usize, usize)], start: usize, old_end: usize, new_len: usize) {
    let sels: Vec<crate::editor::Selection> = carets
        .iter()
        .map(|&(l, c)| {
            let (nl, nc) = super::logic::remap_caret(l, c, start, old_end, new_len);
            let nl = nl.min(ed.line_count() - 1);
            let p = (ed.line_start(nl) + nc).min(ed.line_end(nl));
            crate::editor::Selection::caret(p)
        })
        .collect();
    ed.set_selections(sels);
}
