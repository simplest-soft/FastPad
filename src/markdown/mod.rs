//! A CommonMark-style Markdown parser for the preview: headings, paragraphs, emphasis,
//! code, links, images (as text), lists (nested, task lists), block quotes, rules, tables.

mod block;
mod inline;
mod lines;

use block::blocks;
use lines::expand_tabs;

pub use inline::inline;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    pub task: Option<bool>,
    pub blocks: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading(u8, Vec<Run>),
    Para(Vec<Run>),
    Code { lang: String, text: String },
    Quote(Vec<Node>),
    List { ordered: bool, start: u64, items: Vec<ListItem> },
    Rule,
    Table { header: Vec<Vec<Run>>, align: Vec<Align>, rows: Vec<Vec<Vec<Run>>> },
}

/// A block and its first source line (0-based).
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub line: usize,
    pub block: Block,
}

pub fn parse(text: &str) -> Vec<Node> {
    let lines: Vec<String> = text.split('\n').map(|l| expand_tabs(l.trim_end_matches('\r'))).collect();
    let refs: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
    blocks(&refs, 0, 0)
}

/// Plain text of runs.
pub fn plain(runs: &[Run]) -> String {
    runs.iter().map(|r| r.text.as_str()).collect()
}
