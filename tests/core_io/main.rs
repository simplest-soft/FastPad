//! Core I/O: encodings, storage, recovery, the session database, documents and tabs.

#[path = "../common/mod.rs"]
mod common;
use common::{Rng, TempDir};
use lightpad::document::*;
use lightpad::editor::{JournalOp, Selection};
use lightpad::encoding::*;
use lightpad::recovery::*;
use lightpad::session::*;
use lightpad::storage::*;
use lightpad::tabs::*;
use ropey::Rope;

mod documents;
mod encoding;
mod recovery;
mod session;
mod storage;

fn meta(id: u64, path: Option<&str>) -> TabMeta {
    TabMeta { doc_id: id, path: path.map(String::from), untitled: id as u32, selections: vec![Selection::new(1, 2)], scroll_line: 3.5, ..Default::default() }
}
