//! The accessibility tree snapshot: navigation and change detection.

use super::*;

#[test]
fn snapshot_tree_navigation_and_changes() {
    let mut s = Snapshot { scale: 1.0, ..Default::default() };
    s.nodes.push(Node::new(ROOT, ROOT, Role::Group, "w", RectF::new(0.0, 0.0, 100.0, 100.0)));
    s.nodes.push(Node::new(1, ROOT, Role::TabList, "tabs", RectF::new(0.0, 0.0, 100.0, 20.0)));
    s.nodes.push(Node::new(2, 1, Role::TabItem, "a", RectF::new(0.0, 0.0, 50.0, 20.0)));
    s.nodes.push(Node::new(3, 1, Role::TabItem, "b", RectF::new(50.0, 0.0, 100.0, 20.0)));
    let mut ed = Node::new(4, ROOT, Role::Document, "doc", RectF::new(0.0, 20.0, 100.0, 100.0));
    ed.text = Some(0);
    s.nodes.push(ed);
    s.texts.push(DocText { rope: Rope::from_str("hi"), ..Default::default() });
    assert_eq!(s.children(ROOT).map(|n| n.id).collect::<Vec<_>>(), vec![1, 4]);
    assert_eq!(s.sibling(2, true), Some(3));
    assert_eq!(s.sibling(3, true), None);
    assert_eq!(s.sibling(2, false), None);
    assert_eq!(s.sibling(4, false), Some(1));
    assert_eq!(s.hit(60.0, 10.0), 3);
    assert_eq!(s.hit(10.0, 50.0), 4);
    assert_eq!(s.hit(500.0, 500.0), ROOT);
    assert!(s.text_of(4).is_some() && s.text_of(2).is_none());

    let mut n = s.clone();
    n.focus = 4;
    n.nodes[2].on = true;
    n.texts[0].version = 1;
    n.texts[0].caret = 1;
    let c = ax::diff(&s, &n);
    assert_eq!(c.focus, Some(4));
    assert_eq!(c.props, vec![2]);
    assert_eq!(c.text, vec![4]);
    assert_eq!(c.selection, vec![4]);
    assert!(!c.structure);
    n.nodes.pop();
    assert!(ax::diff(&s, &n).structure);
}
