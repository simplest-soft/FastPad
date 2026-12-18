//! The open documents without a window: ids, untitled numbers, languages and highlighters,
//! finding open files, and where new and opened documents go.

use lightpad::app::workspace::Workspace;
use lightpad::document::Document;
use lightpad::editor::EditKind;
use lightpad::encoding::{Encoding, LineEnding};
use lightpad::syntax::Lang;

fn untitled(ws: &mut Workspace) -> usize {
    let n = ws.next_untitled();
    let id = ws.new_doc_id();
    ws.insert_after_active(Document::new_untitled(id, n, Encoding::Utf8, LineEnding::CrLf))
}

fn temp_file(name: &str, text: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("lightpad-ws-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

#[test]
fn ids_grow_and_untitled_numbers_fill_gaps() {
    let mut ws = Workspace::new(5);
    assert_eq!(ws.current_lang(), Lang::Plain);
    for _ in 0..3 {
        untitled(&mut ws);
    }
    assert_eq!(ws.docs.iter().map(|d| d.untitled).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(ws.next_doc_id, 4);
    ws.docs.remove(1);
    assert_eq!(ws.next_untitled(), 2);
    assert_eq!(ws.closed.limit, 5);
}

#[test]
fn new_documents_go_after_the_active_tab_with_a_highlighter() {
    let mut ws = Workspace::new(0);
    untitled(&mut ws);
    untitled(&mut ws);
    ws.docs.set_active(0);
    let i = untitled(&mut ws);
    assert_eq!(i, 1);
    assert_eq!(ws.docs.as_slice()[1].untitled, 3);
    assert_eq!(ws.hl.len(), 3);
}

#[test]
fn opened_files_replace_an_empty_untitled_tab_only() {
    let mut ws = Workspace::new(0);
    untitled(&mut ws);
    let a = temp_file("a.json", "{}");
    let id = ws.new_doc_id();
    let i = ws.insert_opened(Document::open(id, &a, None, LineEnding::CrLf).unwrap());
    assert_eq!((i, ws.docs.len()), (0, 1), "the empty tab was replaced");
    assert_eq!(ws.hl.len(), 1);
    assert_eq!(ws.current_lang(), Lang::Json);
    assert_eq!(ws.find_open(&a), Some(0));
    // An edited untitled tab is kept.
    let u = untitled(&mut ws);
    ws.docs.get_mut(u).unwrap().editor.replace_selections(EditKind::Typing, |_, _| "x".into());
    let b = temp_file("b.txt", "b");
    let id = ws.new_doc_id();
    let j = ws.insert_opened(Document::open(id, &b, None, LineEnding::CrLf).unwrap());
    assert_eq!((j, ws.docs.len()), (2, 3));
    assert_eq!(ws.find_open(&temp_file("c.txt", "")), None);
    let _ = std::fs::remove_dir_all(a.parent().unwrap());
}

#[test]
fn the_chosen_language_wins_over_detection() {
    let mut ws = Workspace::new(0);
    let i = untitled(&mut ws);
    ws.docs.get_mut(i).unwrap().editor.replace_selections(EditKind::Typing, |_, _| "{\"a\": 1}".into());
    assert_eq!(ws.doc_lang(i), Lang::Json);
    ws.docs.get_mut(i).unwrap().language = Some("plain".into());
    assert_eq!(ws.doc_lang(i), Lang::Plain);
    ws.ensure_highlighter(i);
    assert_eq!(ws.current_lang(), Lang::Plain);
    // Not loaded (a restored tab waiting to load): no highlighter; out of range: nothing.
    ws.docs.get_mut(i).unwrap().loaded = false;
    ws.hl.clear();
    ws.ensure_highlighter(i);
    ws.ensure_highlighter(99);
    assert!(ws.hl.is_empty());
}
