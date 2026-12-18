//! Commands are routed by area: every command id names its area, and each area's handler
//! ignores commands of the other areas (so a command runs in exactly one place).

use lightpad::app::App;
use lightpad::shortcuts::{Command, CommandArea};
use lightpad::testkit::{self, TestApp};
use std::collections::HashSet;

#[test]
fn every_command_id_starts_with_its_area() {
    let mut seen = HashSet::new();
    for &c in Command::ALL {
        let prefix = format!("{:?}.", c.area()).to_lowercase();
        assert!(c.id().starts_with(&prefix), "{c:?} has id {} but area {:?}", c.id(), c.area());
        seen.insert(c.area());
    }
    use CommandArea::*;
    assert_eq!(seen, HashSet::from([File, Tab, Edit, Format, Convert, Search, View, Tools, Help]));
}

type Handler = fn(&mut App, Command);

fn handlers() -> Vec<(&'static [CommandArea], Handler)> {
    use CommandArea::*;
    vec![
        (&[File, Tab], App::exec_file),
        (&[Edit], App::exec_edit),
        (&[Format, Convert], App::exec_format),
        (&[Search], App::exec_search),
        (&[View], App::exec_view),
        (&[Tools, Help], App::exec_tools),
    ]
}

/// What a command could change, to check that nothing did.
fn state(a: &App) -> String {
    format!(
        "{:?} {} {:?} {} {} {} {} {} {}",
        a.ws.docs.len(),
        a.doc().editor.text(),
        a.doc().editor.selections(),
        a.find.open,
        a.keys.is_some(),
        a.compare.is_some(),
        a.doc().word_wrap,
        a.look.zoom,
        a.status_msg
    )
}

#[test]
fn each_handler_ignores_the_other_areas() {
    let t = TestApp::new();
    t.set_text("Some text\nand a second line\n");
    t.set_caret(3);
    let before = t.with(|a| state(a));
    let mut checked = 0;
    for (areas, run) in handlers() {
        for &c in Command::ALL.iter().filter(|c| !areas.contains(&c.area())) {
            t.with(|a| {
                run(a, c);
                assert_eq!(state(a), before, "{c:?} ran in the handler of {areas:?}");
            });
            checked += 1;
        }
    }
    assert!(checked > Command::ALL.len() * 4);
    assert_eq!(testkit::pending(), 0);
}
