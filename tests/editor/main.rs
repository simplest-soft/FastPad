use lightpad::editor::movement::*;
use lightpad::editor::ops::*;
use lightpad::editor::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

mod carets;
mod journal_edges;
mod line_ops;
mod typing;

fn ed(text: &str) -> Editor {
    let mut e = Editor::from_text(text);
    let t = Arc::new(AtomicU64::new(0));
    let t2 = t.clone();
    e.set_clock(Arc::new(move || t2.load(Ordering::SeqCst)));
    e
}

fn type_str(e: &mut Editor, s: &str) {
    for c in s.chars() {
        e.insert(&c.to_string());
    }
}
