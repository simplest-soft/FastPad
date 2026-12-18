//! Language detection and line-based syntax highlighting.
//!
//! Each lexer colours one line at a time and returns a one-byte state for constructs that span
//! lines (block comments, raw strings, here-strings, ...). The `Highlighter` caches the state
//! at regular checkpoints so an edit only invalidates what follows it.

mod highlight;
mod lang;

pub use highlight::Highlighter;

mod lexers;

pub use lexers::lex_line;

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
