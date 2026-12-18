//! Conversions, the Markdown preview and the Explorer menu.

use super::*;

fn windows_delete_tree(key: &str) -> bool {
    use windows::Win32::System::Registry::*;
    let k: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, windows::core::PCWSTR(k.as_ptr())) }.is_ok()
}

#[test]
fn convert_json_to_yaml_and_csv_opens_new_tabs() {
    let t = TestApp::new();
    t.set_text(r#"[{"name": "Ann", "id": "007", "active": true}, {"name": "Bo", "id": 2, "active": false}]"#);
    set_lang(&t, Lang::Json);
    t.exec(Command::ConvertYaml);
    t.wait_work(10);
    assert_eq!(t.tab_count(), 2);
    assert_eq!(t.text(), "- name: Ann\n  id: \"007\"\n  active: true\n- name: Bo\n  id: 2\n  active: false\n");
    t.with(|a| assert_eq!(a.current_lang(), Lang::Yaml));
    t.exec(Command::ConvertCsv);
    t.wait_work(10);
    assert_eq!(t.text(), "name,id,active\nAnn,007,true\nBo,2,false\n");
    t.exec(Command::ConvertToml);
    t.wait_work(10);
    assert!(t.text().contains("[[items]]"), "{}", t.text());
}

#[test]
fn convert_reports_parse_errors() {
    let t = TestApp::new();
    t.set_text("{ broken");
    set_lang(&t, Lang::Json);
    t.exec(Command::ConvertYaml);
    t.wait_work(10);
    assert_eq!(t.tab_count(), 1);
    assert!(testkit::take_messages().join("").contains("JSON error"));
}

#[test]
fn markdown_preview_renders_and_opens_links() {
    let t = TestApp::new();
    t.set_text("# Title\n\nSome **bold** text and a [link](https://example.com).\n\n- item\n- [x] done\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n\n```\ncode\n```\n");
    set_lang(&t, Lang::Markdown);
    t.key("Ctrl+Shift+M");
    t.with(|a| {
        assert!(a.preview_visible());
        a.render();
        assert!(a.geom.preview.is_some());
        assert!(a.preview.items.len() > 5);
        assert_eq!(a.preview.links.len(), 1);
        // Click the link.
        let p = a.geom.preview.unwrap();
        let (r, url) = a.preview.links[0].clone();
        assert_eq!(url, "https://example.com");
        let (x, y) = (p.l + (r.l + r.r) / 2.0, p.t + (r.t + r.b) / 2.0 - a.preview.scroll);
        a.on_mouse_move(x, y);
        assert_eq!(a.preview.hover_link, Some(0));
        a.on_mouse_down(Button::Left, x, y, false, false, false);
    });
    assert_eq!(testkit::opened(), vec!["https://example.com"]);
    // Dragging the divider resizes the panes and saves the setting once.
    t.with(|a| {
        let d = a.geom.divider.unwrap();
        let y = d.t + 50.0;
        a.on_mouse_down(Button::Left, d.l + 2.0, y, false, false, false);
        a.on_mouse_move(a.client.0 * 0.3, y);
        a.on_mouse_up(Button::Left, a.client.0 * 0.3, y);
        assert!((a.settings.markdown_preview_width - 0.7).abs() < 0.02);
    });
    let saved = std::fs::read_to_string(t.dir.join("settings.json")).unwrap();
    assert!(saved.contains("markdown_preview_width"), "{saved}");
    t.key("Ctrl+Shift+M");
    t.with(|a| assert!(!a.preview_visible()));
}

#[test]
fn preview_is_only_for_markdown() {
    let t = TestApp::new();
    t.set_text("plain");
    t.exec(Command::MarkdownPreview);
    t.with(|a| {
        assert!(!a.preview_visible());
        assert!(a.status_msg.contains("Markdown"));
    });
}

#[test]
fn explorer_menu_toggle_uses_a_scratch_key() {
    let t = TestApp::new();
    let root = format!("Software\\LightpadTest\\{}\\Classes\\*\\shell\\Lightpad", std::process::id());
    testkit::set_registry_root(Some(root.clone()));
    assert!(!lightpad::platform::context_menu_installed());
    t.exec(Command::ExplorerMenu);
    assert!(lightpad::platform::context_menu_installed());
    t.with(|a| assert!(a.menu_checked(Command::ExplorerMenu.menu_id())));
    t.exec(Command::ExplorerMenu);
    assert!(!lightpad::platform::context_menu_installed());
    // Remove the scratch tree.
    let _ = lightpad::platform::set_context_menu(false, std::path::Path::new("x"));
    testkit::set_registry_root(None);
    // A key that cannot be created (names are limited to 255 characters): an error box.
    testkit::set_registry_root(Some(format!("Software\\LightpadTest\\{}", "k".repeat(300))));
    t.exec(Command::ExplorerMenu);
    assert!(!testkit::take_messages().is_empty(), "no error shown");
    testkit::set_registry_root(None);
    let _ = windows_delete_tree(&format!("Software\\LightpadTest\\{}", std::process::id()));
}
