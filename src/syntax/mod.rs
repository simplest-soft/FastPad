//! Language detection and line-based syntax highlighting.
//!
//! Each lexer colours one line at a time and returns a one-byte state for constructs that span
//! lines (block comments, raw strings, here-strings, ...). The `Highlighter` caches the state
//! at regular checkpoints so an edit only invalidates what follows it.

mod lexers;

pub use lexers::lex_line;

use ropey::Rope;

/// Lines longer than this are not coloured.
pub const MAX_COLORED_LINE: usize = 4096;
/// Distance between cached states.
pub const CHECKPOINT: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Tok {
    Normal = 0,
    Keyword,
    Type,
    Function,
    String,
    Number,
    Comment,
    Preproc,
    Punct,
    Tag,
    Attribute,
    Variable,
    Constant,
    Heading,
    Emphasis,
    Link,
    Code,
    Escape,
    /// Selected text (never produced by a lexer): drawn in the selection foreground so it
    /// keeps enough contrast on the selection background whatever its syntax colour.
    Selected,
}

pub const TOK_COUNT: usize = 19;

/// A coloured byte range within a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub tok: Tok,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    Plain,
    C,
    Cpp,
    CSharp,
    Java,
    Kotlin,
    Go,
    Rust,
    JavaScript,
    TypeScript,
    Python,
    PowerShell,
    Batch,
    Shell,
    Sql,
    Json,
    Xml,
    Html,
    Css,
    Yaml,
    Toml,
    Ini,
    Markdown,
    Csv,
    Tsv,
}

pub const ALL_LANGS: [Lang; 25] = [
    Lang::Plain,
    Lang::Batch,
    Lang::C,
    Lang::Cpp,
    Lang::CSharp,
    Lang::Css,
    Lang::Csv,
    Lang::Go,
    Lang::Html,
    Lang::Ini,
    Lang::Java,
    Lang::JavaScript,
    Lang::Json,
    Lang::Kotlin,
    Lang::Markdown,
    Lang::PowerShell,
    Lang::Python,
    Lang::Rust,
    Lang::Shell,
    Lang::Sql,
    Lang::Toml,
    Lang::Tsv,
    Lang::TypeScript,
    Lang::Xml,
    Lang::Yaml,
];

impl Lang {
    pub fn id(self) -> &'static str {
        match self {
            Lang::Plain => "plain",
            Lang::C => "c",
            Lang::Cpp => "cpp",
            Lang::CSharp => "csharp",
            Lang::Java => "java",
            Lang::Kotlin => "kotlin",
            Lang::Go => "go",
            Lang::Rust => "rust",
            Lang::JavaScript => "javascript",
            Lang::TypeScript => "typescript",
            Lang::Python => "python",
            Lang::PowerShell => "powershell",
            Lang::Batch => "batch",
            Lang::Shell => "shell",
            Lang::Sql => "sql",
            Lang::Json => "json",
            Lang::Xml => "xml",
            Lang::Html => "html",
            Lang::Css => "css",
            Lang::Yaml => "yaml",
            Lang::Toml => "toml",
            Lang::Ini => "ini",
            Lang::Markdown => "markdown",
            Lang::Csv => "csv",
            Lang::Tsv => "tsv",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::Plain => "Plain Text",
            Lang::C => "C",
            Lang::Cpp => "C++",
            Lang::CSharp => "C#",
            Lang::Java => "Java",
            Lang::Kotlin => "Kotlin",
            Lang::Go => "Go",
            Lang::Rust => "Rust",
            Lang::JavaScript => "JavaScript",
            Lang::TypeScript => "TypeScript",
            Lang::Python => "Python",
            Lang::PowerShell => "PowerShell",
            Lang::Batch => "Batch",
            Lang::Shell => "Shell",
            Lang::Sql => "SQL",
            Lang::Json => "JSON",
            Lang::Xml => "XML",
            Lang::Html => "HTML",
            Lang::Css => "CSS",
            Lang::Yaml => "YAML",
            Lang::Toml => "TOML",
            Lang::Ini => "INI",
            Lang::Markdown => "Markdown",
            Lang::Csv => "CSV",
            Lang::Tsv => "TSV",
        }
    }

    pub fn from_id(id: &str) -> Option<Lang> {
        let id = id.to_ascii_lowercase();
        ALL_LANGS.iter().copied().find(|l| l.id() == id).or(match id.as_str() {
            "text" | "txt" => Some(Lang::Plain),
            "c++" => Some(Lang::Cpp),
            "c#" | "cs" => Some(Lang::CSharp),
            "js" => Some(Lang::JavaScript),
            "ts" => Some(Lang::TypeScript),
            "py" => Some(Lang::Python),
            "ps1" | "pwsh" => Some(Lang::PowerShell),
            "bat" | "cmd" => Some(Lang::Batch),
            "sh" | "bash" | "zsh" => Some(Lang::Shell),
            "md" => Some(Lang::Markdown),
            "yml" => Some(Lang::Yaml),
            "scss" | "less" => Some(Lang::Css),
            "rs" => Some(Lang::Rust),
            "kt" => Some(Lang::Kotlin),
            _ => None,
        })
    }

    /// Detects the language from a file name (extension or well-known names).
    pub fn from_file_name(name: &str) -> Option<Lang> {
        let lower = name.to_ascii_lowercase();
        let base = lower.rsplit(['\\', '/']).next().unwrap_or(&lower);
        match base {
            "dockerfile" | "makefile" | ".bashrc" | ".bash_profile" | ".zshrc" | ".profile" | "pkgbuild" => return Some(Lang::Shell),
            ".gitconfig" | ".editorconfig" | "desktop.ini" | ".npmrc" => return Some(Lang::Ini),
            "cargo.lock" | "pipfile" => return Some(Lang::Toml),
            ".gitignore" | ".gitattributes" => return Some(Lang::Plain),
            _ => {}
        }
        if base.starts_with("dockerfile.") {
            return Some(Lang::Shell);
        }
        let ext = base.rsplit_once('.').map(|(_, e)| e)?;
        Some(match ext {
            "c" | "h" => Lang::C,
            "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "inl" | "ino" => Lang::Cpp,
            "cs" | "csx" => Lang::CSharp,
            "java" => Lang::Java,
            "kt" | "kts" => Lang::Kotlin,
            "go" => Lang::Go,
            "rs" => Lang::Rust,
            "js" | "mjs" | "cjs" | "jsx" => Lang::JavaScript,
            "ts" | "mts" | "cts" | "tsx" => Lang::TypeScript,
            "py" | "pyw" | "pyi" => Lang::Python,
            "ps1" | "psm1" | "psd1" => Lang::PowerShell,
            "bat" | "cmd" => Lang::Batch,
            "sh" | "bash" | "zsh" | "ksh" => Lang::Shell,
            "sql" => Lang::Sql,
            "json" | "jsonc" | "json5" | "geojson" | "webmanifest" | "ipynb" => Lang::Json,
            "xml" | "xsd" | "xsl" | "xslt" | "svg" | "csproj" | "vcxproj" | "props" | "targets" | "wxs" | "resx" | "config" | "nuspec" | "plist" | "xaml" | "manifest" => Lang::Xml,
            "html" | "htm" | "xhtml" | "vue" => Lang::Html,
            "css" | "scss" | "sass" | "less" => Lang::Css,
            "yaml" | "yml" => Lang::Yaml,
            "toml" => Lang::Toml,
            "ini" | "cfg" | "inf" | "reg" | "properties" | "conf" => Lang::Ini,
            "md" | "markdown" | "mdown" | "mkd" => Lang::Markdown,
            "csv" => Lang::Csv,
            "tsv" | "tab" => Lang::Tsv,
            "txt" | "log" | "text" => Lang::Plain,
            _ => return None,
        })
    }

    /// Detects the language from the start of the content.
    pub fn from_content(text: &str) -> Option<Lang> {
        let t = text.trim_start_matches('\u{FEFF}').trim_start();
        if t.is_empty() {
            return None;
        }
        if let Some(first) = t.lines().next()
            && first.starts_with("#!")
        {
            let f = first.to_ascii_lowercase();
            return Some(if f.contains("python") {
                Lang::Python
            } else if f.contains("pwsh") || f.contains("powershell") {
                Lang::PowerShell
            } else if f.contains("node") || f.contains("deno") {
                Lang::JavaScript
            } else {
                Lang::Shell
            });
        }
        let lower: String = t.chars().take(200).collect::<String>().to_ascii_lowercase();
        if lower.starts_with("<!doctype html") || lower.starts_with("<html") {
            return Some(Lang::Html);
        }
        if lower.starts_with("<?xml") || lower.starts_with("<svg") {
            return Some(Lang::Xml);
        }
        if (t.starts_with('{') || t.starts_with('[')) && looks_like_json(t) {
            return Some(Lang::Json);
        }
        if t.starts_with("---\n") || t.starts_with("---\r\n") || lower.starts_with("%yaml") {
            return Some(Lang::Yaml);
        }
        if lower.starts_with("@echo off") {
            return Some(Lang::Batch);
        }
        if t.starts_with("<") && t.contains("</") {
            return Some(Lang::Xml);
        }
        None
    }

    /// File name first, then content; `Plain` when nothing matches.
    pub fn detect(file_name: Option<&str>, content: &str) -> Lang {
        file_name.and_then(Lang::from_file_name).or_else(|| Lang::from_content(content)).unwrap_or(Lang::Plain)
    }

    /// Line comment prefix (for documentation and formatting helpers).
    pub fn is_brace_language(self) -> bool {
        matches!(
            self,
            Lang::C
                | Lang::Cpp
                | Lang::CSharp
                | Lang::Java
                | Lang::Kotlin
                | Lang::Go
                | Lang::Rust
                | Lang::JavaScript
                | Lang::TypeScript
                | Lang::Css
                | Lang::Json
                | Lang::PowerShell
        )
    }
}

/// Heuristic JSON check on the first few KB: balanced structure characters, quoted keys.
fn looks_like_json(t: &str) -> bool {
    let sample: &str = &t[..t.len().min(4096)];
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for c in sample.chars() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            ';' | '=' | '<' => return false,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    let after = sample[1..].trim_start();
    after.starts_with('"')
        || after.starts_with('}')
        || after.starts_with(']')
        || after.starts_with('{')
        || after.starts_with('[')
        || after.chars().next().is_some_and(|c| c.is_ascii_digit() || c == '-' || c == 't' || c == 'f' || c == 'n')
}

/// Incremental state cache for one document.
pub struct Highlighter {
    pub lang: Lang,
    /// `states[i]` = lexer state at the start of line `i * CHECKPOINT`.
    states: Vec<u8>,
    /// Number of leading entries of `states` that are valid.
    valid: usize,
    pub spans_buf: Vec<Span>,
}

impl Highlighter {
    pub fn new(lang: Lang) -> Self {
        Highlighter { lang, states: vec![0], valid: 1, spans_buf: Vec::new() }
    }

    pub fn set_lang(&mut self, lang: Lang) {
        if lang != self.lang {
            self.lang = lang;
            self.invalidate_from(0);
        }
    }

    /// Marks states after `line` invalid.
    pub fn invalidate_from(&mut self, line: usize) {
        let cp = line / CHECKPOINT + 1;
        self.valid = self.valid.min(cp).max(1);
        self.states.truncate(self.valid);
    }

    /// Number of lines whose start state is known without scanning.
    pub fn valid_lines(&self) -> usize {
        (self.valid - 1) * CHECKPOINT
    }

    /// Advances the cached states towards `target_line`, spending at most `budget_bytes`.
    /// Returns true when the state at `target_line`'s checkpoint is available.
    pub fn catch_up(&mut self, rope: &Rope, target_line: usize, budget_bytes: usize) -> bool {
        let target_cp = target_line / CHECKPOINT;
        let mut spent = 0usize;
        let mut buf = String::new();
        let mut spans = Vec::new();
        while self.valid <= target_cp {
            let cp = self.valid - 1;
            let mut state = self.states[cp];
            let start = cp * CHECKPOINT;
            let end = (start + CHECKPOINT).min(rope.len_lines());
            if start >= rope.len_lines() {
                return true;
            }
            for line in start..end {
                let l = rope.line(line);
                spent += l.len_bytes();
                state = self.state_after(l, state, &mut buf, &mut spans);
            }
            self.states.push(state);
            self.valid += 1;
            if spent >= budget_bytes && self.valid <= target_cp {
                return false;
            }
        }
        true
    }

    fn state_after(&self, l: ropey::RopeSlice, state: u8, buf: &mut String, spans: &mut Vec<Span>) -> u8 {
        if l.len_chars() > MAX_COLORED_LINE {
            return state;
        }
        buf.clear();
        for c in l.chunks() {
            buf.push_str(c);
        }
        let t = buf.trim_end_matches(['\r', '\n']);
        spans.clear();
        lex_line(self.lang, t, state, spans)
    }

    /// Start state of `line`, if known (scans from the nearest checkpoint).
    pub fn state_at(&mut self, rope: &Rope, line: usize) -> Option<u8> {
        let cp = line / CHECKPOINT;
        if cp >= self.valid {
            return None;
        }
        let mut state = self.states[cp];
        let mut buf = String::new();
        let mut spans = Vec::new();
        for l in cp * CHECKPOINT..line.min(rope.len_lines()) {
            state = self.state_after(rope.line(l), state, &mut buf, &mut spans);
        }
        Some(state)
    }

    /// Spans for consecutive lines starting at `first` (with known start state `state`).
    pub fn highlight_lines(&self, lines: &[&str], mut state: u8) -> Vec<Vec<Span>> {
        let mut out = Vec::with_capacity(lines.len());
        for l in lines {
            let mut spans = Vec::new();
            if l.len() <= MAX_COLORED_LINE * 4 && l.chars().count() <= MAX_COLORED_LINE {
                state = lex_line(self.lang, l, state, &mut spans);
            }
            out.push(spans);
        }
        out
    }
}
