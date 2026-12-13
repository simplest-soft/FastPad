//! Native menus (menu bar, tab context menu), menu id mapping and dark menu-bar drawing.

use crate::platform::wide;
use crate::shortcuts::{Command, Keymap};
use crate::syntax::{ALL_LANGS, Lang};
use crate::ui::gfx::Color;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

pub const LANG_AUTO_ID: u16 = 4999;
pub const LANG_BASE_ID: u16 = 5000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    Command(Command),
    /// `None` = automatic detection.
    Language(Option<Lang>),
}

/// Maps a menu item id to its action.
pub fn action_for_id(id: u16) -> Option<MenuAction> {
    if id == LANG_AUTO_ID {
        return Some(MenuAction::Language(None));
    }
    if id >= LANG_BASE_ID {
        return ALL_LANGS.get((id - LANG_BASE_ID) as usize).map(|l| MenuAction::Language(Some(*l)));
    }
    Command::from_menu_id(id).map(MenuAction::Command)
}

pub fn lang_menu_id(l: Lang) -> u16 {
    LANG_BASE_ID + ALL_LANGS.iter().position(|x| *x == l).unwrap_or(0) as u16
}

enum Item {
    Cmd(Command),
    Sep,
    Sub(&'static str, Vec<Item>),
    Languages,
}

use Command::*;
use Item::*;

fn structure() -> Vec<(&'static str, Vec<Item>)> {
    vec![
        (
            "&File",
            vec![
                Cmd(NewTab),
                Cmd(Open),
                Sep,
                Cmd(Save),
                Cmd(SaveAs),
                Cmd(SaveAll),
                Cmd(Reload),
                Sub("Reopen with &Encoding", vec![Cmd(ReopenUtf8), Cmd(ReopenUtf16Le), Cmd(ReopenUtf16Be), Cmd(ReopenAnsi)]),
                Sep,
                Cmd(CloseTab),
                Cmd(CloseOthers),
                Cmd(CloseAll),
                Cmd(ReopenClosed),
                Sep,
                Cmd(Exit),
            ],
        ),
        (
            "&Edit",
            vec![
                Cmd(Undo),
                Cmd(Redo),
                Sep,
                Cmd(Cut),
                Cmd(Copy),
                Cmd(Paste),
                Cmd(SelectAll),
                Cmd(SelectLine),
                Sep,
                Sub(
                    "&Lines",
                    vec![
                        Cmd(DuplicateLine),
                        Cmd(DeleteLine),
                        Cmd(MoveLineUp),
                        Cmd(MoveLineDown),
                        Cmd(JoinLines),
                        Sep,
                        Cmd(Indent),
                        Cmd(Unindent),
                        Sep,
                        Cmd(TrimTrailing),
                        Cmd(TabsToSpaces),
                        Cmd(SpacesToTabs),
                    ],
                ),
                Sub("C&ase", vec![Cmd(UpperCase), Cmd(LowerCase), Cmd(TitleCase)]),
                Sub("&Multiple Carets", vec![Cmd(AddCaretAbove), Cmd(AddCaretBelow)]),
                Cmd(InsertDateTime),
                Sep,
                Cmd(FormatDocument),
                Cmd(Minify),
                Cmd(Reindent),
                Sub(
                    "In&dentation",
                    vec![
                        Cmd(IndentSpaces),
                        Cmd(IndentTabs),
                        Sep,
                        Cmd(IndentSize2),
                        Cmd(IndentSize3),
                        Cmd(IndentSize4),
                        Cmd(IndentSize8),
                        Sep,
                        Cmd(IndentDetect),
                        Cmd(IndentDefault),
                    ],
                ),
                Sub("Con&vert", vec![Cmd(ConvertJson), Cmd(ConvertYaml), Cmd(ConvertXml), Cmd(ConvertCsv), Cmd(ConvertTsv), Cmd(ConvertToml)]),
                Sep,
                Sub("Line E&ndings", vec![Cmd(EolCrlf), Cmd(EolLf), Cmd(EolCr)]),
                Sub("Enc&oding", vec![Cmd(EncUtf8), Cmd(EncUtf8Bom), Cmd(EncUtf16Le), Cmd(EncUtf16Be), Cmd(EncAnsi)]),
            ],
        ),
        ("&Search", vec![Cmd(Find), Cmd(Replace), Cmd(FindNext), Cmd(FindPrev), Cmd(FindInTabs), Sep, Cmd(GoToLine)]),
        (
            "&View",
            vec![
                Cmd(WordWrap),
                Cmd(LineNumbers),
                Cmd(HighlightLine),
                Cmd(StatusBar),
                Sep,
                Cmd(ZoomIn),
                Cmd(ZoomOut),
                Cmd(ZoomReset),
                Sep,
                Cmd(MarkdownPreview),
                Sep,
                Sub("&Theme", vec![Cmd(ThemeLight), Cmd(ThemeDark), Cmd(ThemeSystem)]),
                Cmd(ChooseFont),
                Sub("Lan&guage", vec![Languages]),
            ],
        ),
        (
            "&Tools",
            vec![
                Cmd(Compare),
                Cmd(NextDiff),
                Cmd(PrevDiff),
                Cmd(CompareRefresh),
                Cmd(CompareIgnoreWs),
                Cmd(CompareIgnoreCase),
                Cmd(CloseCompare),
                Sep,
                Cmd(Settings),
                Cmd(ExplorerMenu),
            ],
        ),
        ("&Help", vec![Cmd(ShowShortcuts), Cmd(About)]),
    ]
}

fn append(menu: HMENU, items: &[Item], km: &Keymap) {
    for it in items {
        unsafe {
            match it {
                Cmd(c) => {
                    let keys = km.display_for(*c);
                    let label = if keys.is_empty() { c.label().to_string() } else { format!("{}\t{}", c.label(), keys) };
                    let w = wide(&label);
                    let _ = AppendMenuW(menu, MF_STRING, c.menu_id() as usize, PCWSTR(w.as_ptr()));
                }
                Sep => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                Sub(label, children) => {
                    let sub = CreatePopupMenu().unwrap();
                    append(sub, children, km);
                    let w = wide(label);
                    let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr()));
                }
                Languages => {
                    let w = wide("&Auto Detect");
                    let _ = AppendMenuW(menu, MF_STRING, LANG_AUTO_ID as usize, PCWSTR(w.as_ptr()));
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                    for l in ALL_LANGS {
                        let w = wide(l.name());
                        let _ = AppendMenuW(menu, MF_STRING, lang_menu_id(l) as usize, PCWSTR(w.as_ptr()));
                    }
                }
            }
        }
    }
}

/// Builds the menu bar with shortcut texts from `km`.
pub fn build_menu_bar(km: &Keymap) -> HMENU {
    unsafe {
        let bar = CreateMenu().unwrap();
        for (title, items) in structure() {
            let sub = CreatePopupMenu().unwrap();
            append(sub, &items, km);
            let w = wide(title);
            let _ = AppendMenuW(bar, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr()));
        }
        bar
    }
}

/// Index of the top-level menu ("&View" = 3) for status-bar clicks.
pub fn top_menu_index(name: &str) -> Option<u32> {
    structure().iter().position(|(t, _)| t.replace('&', "") == name).map(|i| i as u32)
}

/// Popup menu with the given commands (None = separator).
pub fn build_popup(items: &[Option<Command>], km: &Keymap) -> HMENU {
    let items: Vec<Item> = items.iter().map(|c| c.map(Cmd).unwrap_or(Sep)).collect();
    unsafe {
        let m = CreatePopupMenu().unwrap();
        append(m, &items, km);
        m
    }
}

/// Popup menu of languages.
pub fn build_language_popup(km: &Keymap) -> HMENU {
    unsafe {
        let m = CreatePopupMenu().unwrap();
        append(m, &[Languages], km);
        m
    }
}

/// Popup menu listing labels with ids starting at `base`.
pub fn build_list_popup(labels: &[String], base: u32) -> HMENU {
    unsafe {
        let m = CreatePopupMenu().unwrap();
        for (i, l) in labels.iter().enumerate() {
            let w = wide(&l.replace('&', "&&"));
            let _ = AppendMenuW(m, MF_STRING, (base + i as u32) as usize, PCWSTR(w.as_ptr()));
        }
        m
    }
}

/// Sets check marks / enabled states for every command item in `menu` (recursively).
pub fn update_states(menu: HMENU, checked: &dyn Fn(u16) -> bool, enabled: &dyn Fn(u16) -> bool) {
    unsafe {
        let n = GetMenuItemCount(Some(menu));
        for i in 0..n.max(0) {
            let sub = GetSubMenu(menu, i);
            if !sub.is_invalid() {
                update_states(sub, checked, enabled);
                continue;
            }
            let id = GetMenuItemID(menu, i);
            if id == u32::MAX || id == 0 {
                continue;
            }
            let id = id as u16;
            CheckMenuItem(menu, id as u32, (if checked(id) { MF_CHECKED } else { MF_UNCHECKED }).0);
            let _ = EnableMenuItem(menu, id as u32, if enabled(id) { MF_ENABLED } else { MF_GRAYED });
        }
    }
}

// ------------------------------------------------------------------ dark menus

pub const WM_UAHDRAWMENU: u32 = 0x0091;
pub const WM_UAHDRAWMENUITEM: u32 = 0x0092;

#[repr(C)]
struct UahMenu {
    hmenu: HMENU,
    hdc: HDC,
    flags: u32,
}

#[repr(C)]
struct UahDrawMenuItem {
    dis: windows::Win32::UI::Controls::DRAWITEMSTRUCT,
    um: UahMenu,
    position: i32,
}

/// Colours of the custom-drawn (dark) menu bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuColors {
    pub bg: Color,
    pub hover: Color,
    pub fg: Color,
    pub disabled: Color,
}

thread_local! {
    static DARK_MENU: std::cell::Cell<Option<MenuColors>> = const { std::cell::Cell::new(None) };
}

/// Remembers the menu bar colours (None: Windows draws a light bar), for menu bar paints that
/// arrive while the app state is busy, such as the synchronous repaint of a theme change.
pub fn remember_colors(c: Option<MenuColors>) {
    DARK_MENU.with(|m| m.set(c));
}

/// The colours given to [`remember_colors`] last on this thread.
pub fn remembered_colors() -> Option<MenuColors> {
    DARK_MENU.with(|m| m.get())
}

/// Enables dark popup menus through uxtheme's (undocumented) SetPreferredAppMode.
pub fn set_preferred_app_mode(dark: bool) {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::{PCSTR, w};
    unsafe {
        let Ok(lib) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        // Ordinal 135: SetPreferredAppMode(mode) (1 = allow dark, 3 = force light); 136: FlushMenuThemes.
        if let Some(f) = GetProcAddress(lib, PCSTR(135usize as *const u8)) {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(if dark { 2 } else { 3 });
        }
        if let Some(f) = GetProcAddress(lib, PCSTR(136usize as *const u8)) {
            let f: unsafe extern "system" fn() = std::mem::transmute(f);
            f();
        }
    }
}

fn fill(hdc: HDC, rc: &RECT, c: Color) {
    unsafe {
        SetDCBrushColor(hdc, c.colorref());
        FillRect(hdc, rc, HBRUSH(GetStockObject(DC_BRUSH).0));
    }
}

/// Paints the menu bar background (WM_UAHDRAWMENU).
pub fn draw_menu_bar(hwnd: HWND, lparam: LPARAM, bg: Color) {
    let um = unsafe { &*(lparam.0 as *const UahMenu) };
    let mut mbi = MENUBARINFO { cbSize: std::mem::size_of::<MENUBARINFO>() as u32, ..Default::default() };
    unsafe {
        if GetMenuBarInfo(hwnd, OBJID_MENU, 0, &mut mbi).is_err() {
            return;
        }
        let mut wr = RECT::default();
        let _ = GetWindowRect(hwnd, &mut wr);
        let mut rc = mbi.rcBar;
        let _ = OffsetRect(&mut rc, -wr.left, -wr.top);
        rc.top -= 1;
        fill(um.hdc, &rc, bg);
    }
}

/// Paints one menu bar item (WM_UAHDRAWMENUITEM).
pub fn draw_menu_item(lparam: LPARAM, c: &MenuColors) {
    let MenuColors { bg, hover, fg, disabled } = *c;
    use windows::Win32::UI::Controls::*;
    let it = unsafe { &*(lparam.0 as *const UahDrawMenuItem) };
    let mut buf = [0u16; 256];
    let len = unsafe { GetMenuStringW(it.um.hmenu, it.position as u32, Some(&mut buf), MF_BYPOSITION) };
    let state = it.dis.itemState;
    let hot = state.0 & (ODS_HOTLIGHT.0 | ODS_SELECTED.0) != 0;
    let grey = state.0 & (ODS_GRAYED.0 | ODS_DISABLED.0) != 0;
    let mut flags = DT_CENTER | DT_SINGLELINE | DT_VCENTER;
    if state.0 & ODS_NOACCEL.0 != 0 {
        flags |= DT_HIDEPREFIX;
    }
    unsafe {
        fill(it.um.hdc, &it.dis.rcItem, if hot { hover } else { bg });
        SetBkMode(it.um.hdc, TRANSPARENT);
        SetTextColor(it.um.hdc, if grey { disabled } else { fg }.colorref());
        let mut rc = it.dis.rcItem;
        DrawTextW(it.um.hdc, &mut buf[..len.max(0) as usize], &mut rc, flags);
    }
}

/// Covers the light line Windows draws under the menu bar (after WM_NCPAINT/WM_NCACTIVATE).
pub fn draw_menu_underline(hwnd: HWND, bg: Color) {
    unsafe {
        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        let mut pts = [POINT { x: cr.left, y: cr.top }, POINT { x: cr.right, y: cr.top }];
        MapWindowPoints(Some(hwnd), None, &mut pts);
        let mut wr = RECT::default();
        let _ = GetWindowRect(hwnd, &mut wr);
        let rc = RECT { left: pts[0].x - wr.left, top: pts[0].y - wr.top - 1, right: pts[1].x - wr.left, bottom: pts[0].y - wr.top };
        let hdc = GetWindowDC(Some(hwnd));
        fill(hdc, &rc, bg);
        ReleaseDC(Some(hwnd), hdc);
    }
}
