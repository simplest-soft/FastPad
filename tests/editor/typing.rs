//! Typing, undo groups and the dirty state.

use super::*;

fn ed_clock(text: &str) -> (Editor, Arc<AtomicU64>) {
    let mut e = Editor::from_text(text);
    let t = Arc::new(AtomicU64::new(0));
    let t2 = t.clone();
    e.set_clock(Arc::new(move || t2.load(Ordering::SeqCst)));
    (e, t)
}

#[test]
fn typing_and_coalesced_undo() {
    let (mut e, clock) = ed_clock("");
    type_str(&mut e, "hello");
    assert_eq!(e.text(), "hello");
    clock.store(2000, Ordering::SeqCst);
    type_str(&mut e, "abc");
    assert_eq!(e.text(), "helloabc");
    assert!(e.undo());
    assert_eq!(e.text(), "hello");
    assert!(e.undo());
    assert_eq!(e.text(), "");
    assert!(!e.undo());
    assert!(e.redo());
    assert!(e.redo());
    assert_eq!(e.text(), "helloabc");
    assert!(!e.redo());
}

#[test]
fn space_breaks_typing_group() {
    let mut e = ed("");
    type_str(&mut e, "ab cd");
    e.undo();
    assert_eq!(e.text(), "ab");
}

#[test]
fn caret_move_seals_group() {
    let mut e = ed("");
    type_str(&mut e, "ab");
    e.move_carets(Motion::Left, false);
    type_str(&mut e, "x");
    assert_eq!(e.text(), "axb");
    e.undo();
    assert_eq!(e.text(), "ab");
}

#[test]
fn dirty_state_follows_undo() {
    let mut e = ed("x");
    let saved = e.state_id();
    type_str(&mut e, "a");
    assert_ne!(e.state_id(), saved);
    e.undo();
    assert_eq!(e.state_id(), saved);
    e.redo();
    assert_ne!(e.state_id(), saved);
}
