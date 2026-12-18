//! Colour contrast of every palette, contrast themes and WCAG ratios.

use super::*;

/// Text pairs (4.5:1) and control pairs (3:1) every palette must meet.
fn check_palette(name: &str, p: &Palette) {
    let mut fails = Vec::new();
    let mut text = |what: &str, fg: Color, bg: Color| {
        let r = contrast_ratio(fg, bg);
        if r < 4.5 {
            fails.push(format!("{name}: {what} {r:.2} < 4.5"));
        }
    };
    text("fg/bg", p.fg, p.bg);
    text("fg/current_line", p.fg, p.current_line);
    text("muted/bg", p.muted, p.bg);
    text("muted/chrome", p.muted, p.chrome_bg);
    text("muted/input", p.muted, p.input_bg);
    text("gutter", p.gutter_fg, p.gutter_bg);
    text("gutter active", p.gutter_fg_active, p.gutter_bg);
    text("tab active", p.tab_fg, p.tab_active_bg);
    text("tab inactive", p.tab_fg_inactive, p.chrome_bg);
    text("tab hover", p.tab_fg_inactive, p.tab_hover_bg);
    text("status", p.status_fg, p.status_bg);
    text("status hover", p.status_fg, p.status_hover);
    text("input", p.fg, p.input_bg);
    text("button", p.fg, p.button_bg);
    text("button hover", p.fg, p.button_hover);
    text("button on", p.fg, p.button_on);
    text("find match", p.fg, p.find_match);
    text("find current", p.fg, p.find_current);
    text("link", p.link, p.bg);
    text("error/bg", p.error, p.bg);
    text("error/chrome", p.error, p.chrome_bg);
    text("selected text", p.selection_fg, p.selection);
    text("selected text (unfocused)", p.selection_fg, p.selection_inactive);
    text("fg/code", p.fg, p.code_bg);
    for (what, bg) in [("diff added", p.diff_added), ("diff deleted", p.diff_deleted), ("diff modified", p.diff_modified), ("diff char", p.diff_char)] {
        text(what, p.fg, bg);
    }
    for t in 0..TOK_COUNT {
        if t == Tok::Selected as usize {
            continue;
        }
        let c = if t == Tok::Normal as usize { p.fg } else { p.tokens[t] };
        text(&format!("token {t}/bg"), c, p.bg);
        text(&format!("token {t}/current line"), c, p.current_line);
    }
    let mut ui = |what: &str, a: Color, b: Color| {
        let r = contrast_ratio(a, b);
        if r < 3.0 {
            fails.push(format!("{name}: {what} {r:.2} < 3"));
        }
    };
    ui("input border/input", p.input_border, p.input_bg);
    ui("input border/chrome", p.input_border, p.chrome_bg);
    ui("focused border/input", p.accent, p.input_bg);
    ui("focused border/chrome", p.accent, p.chrome_bg);
    ui("scroll thumb", p.scroll_thumb, p.bg);
    ui("find outline/bg", p.find_border, p.bg);
    ui("caret/bg", p.caret, p.bg);
    ui("caret/current line", p.caret, p.current_line);
    ui("quote bar", p.quote_bar, p.bg);
    ui("selection outline/bg", p.selection_border, p.bg);
    ui("selection outline/current line", p.selection_border, p.current_line);
    ui("unfocused selection outline/bg", p.selection_border_inactive, p.bg);
    ui("unfocused selection outline/current line", p.selection_border_inactive, p.current_line);
    ui("focus ring/status", p.accent, p.status_bg);
    ui("focus ring/tab", p.accent, p.tab_active_bg);
    ui("focus ring/button", p.accent, p.button_bg);
    ui("focus ring/preview", p.accent, p.bg);
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

/// The "Night sky" and "Desert" contrast themes of Windows 11.
fn contrast_theme(dark: bool) -> impl Fn(i32) -> Color {
    move |i| {
        let c = match (dark, i) {
            (true, 5 | 15) => 0x000000,
            (true, 8 | 18) => 0xFFFFFF,
            (true, 13) => 0xD6B4FD,
            (true, 14) => 0x2B2B2B,
            (true, 17) => 0xA6A6A6,
            (true, 26) => 0x8080FF,
            (false, 5 | 15) => 0xFFFAEF,
            (false, 8 | 18) => 0x3D3D3D,
            (false, 13) => 0x903909,
            (false, 14) => 0xFFF5E3,
            (false, 17) => 0x676767,
            (false, 26) => 0x1C5E75,
            _ => 0x808080,
        };
        rgb(c)
    }
}

#[test]
fn light_and_dark_palettes_meet_contrast_minimums() {
    check_palette("light", &Palette::light());
    check_palette("dark", &Palette::dark());
}

#[test]
fn high_contrast_palette_uses_system_colours() {
    for dark in [true, false] {
        let sys = contrast_theme(dark);
        let p = Palette::high_contrast(&sys);
        assert!(p.high_contrast);
        assert_eq!(p.dark, dark);
        assert_eq!(p.bg, sys(5));
        assert_eq!(p.fg, sys(8));
        assert_eq!(p.selection, sys(13));
        assert_eq!(p.selection_fg, sys(14));
        assert_eq!(p.link, sys(26));
        // No syntax colours: every token is the window text colour, except links.
        for (t, &got) in p.tokens.iter().enumerate() {
            let want = if t == Tok::Link as usize {
                sys(26)
            } else if t == Tok::Selected as usize {
                sys(14)
            } else {
                sys(8)
            };
            assert_eq!(got, want, "token {t}");
        }
        assert_eq!(p.slots()[Tok::Selected as usize], sys(14));
    }
}

#[test]
fn contrast_ratio_matches_wcag_examples() {
    assert!((contrast_ratio(rgb(0x000000), rgb(0xFFFFFF)) - 21.0).abs() < 0.01);
    assert!((contrast_ratio(rgb(0x777777), rgb(0xFFFFFF)) - 4.48).abs() < 0.01);
    assert!((contrast_ratio(rgb(0xFFFFFF), rgb(0xFFFFFF)) - 1.0).abs() < 1e-9);
}

#[test]
fn selected_text_gets_its_own_colour() {
    let spans = [Span { start: 0, end: 5, tok: Tok::Keyword }, Span { start: 6, end: 10, tok: Tok::String }];
    let out = logic::overlay_selected(&spans, &[(3, 8)]);
    assert_eq!(out, vec![Span { start: 0, end: 3, tok: Tok::Keyword }, Span { start: 3, end: 8, tok: Tok::Selected }, Span { start: 8, end: 10, tok: Tok::String }]);
    // Several ranges, one inside a span.
    let out = logic::overlay_selected(&[Span { start: 0, end: 10, tok: Tok::Comment }], &[(2, 3), (5, 7)]);
    let toks: Vec<(u32, u32, Tok)> = out.iter().map(|s| (s.start, s.end, s.tok)).collect();
    assert_eq!(toks, vec![(0, 2, Tok::Comment), (2, 3, Tok::Selected), (3, 5, Tok::Comment), (5, 7, Tok::Selected), (7, 10, Tok::Comment)]);
    // Empty ranges are ignored.
    assert_eq!(logic::overlay_selected(&spans, &[(4, 4)]), spans.to_vec());
}
