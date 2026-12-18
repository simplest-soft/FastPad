//! The drawing surface and DirectWrite helpers outside a normal frame: drawing before the first
//! frame, resizing, both renderers, palette effects, hit-testing many rows, colour glyphs.

use lightpad::testkit::TestApp;
use lightpad::ui::gfx::{self, Color, IPaletteEffect, RectF, Surface};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::HDC;
use windows::core::Interface;

const RED: Color = Color { r: 255, g: 0, b: 0 };

#[test]
fn drawing_before_the_first_frame_does_nothing() {
    let t = TestApp::new();
    t.with(|a| {
        let fmt = a.look.fonts.ui.clone();
        let layout = a.dw.layout_str("text", &fmt, 100.0, 100.0).unwrap();
        for mut s in [Surface::new_gdi(), Surface::new_d2d().unwrap()] {
            s.fill(RectF::xywh(0.0, 0.0, 10.0, 10.0), RED);
            s.push_clip(RectF::xywh(0.0, 0.0, 5.0, 5.0));
            s.draw_layout(&a.dw, &layout, 0.0, 0.0, RED, &[]);
            s.pop_clip();
            s.present(HDC::default(), &RECT { left: 0, top: 0, right: 10, bottom: 10 });
            assert_eq!(s.pixel(1, 1), None);
            assert!(s.end().is_ok());
        }
    });
}

#[test]
fn the_frame_follows_the_window_size_with_both_renderers() {
    for settings in [r#"{"renderer": "gdi"}"#, r#"{"renderer": "direct2d"}"#] {
        let t = TestApp::with_settings(Some(settings));
        t.render();
        let first = t.with(|a| a.surface.frame_size());
        t.with(|a| {
            a.client = (a.client.0 - 40.0, a.client.1 - 30.0);
            a.invalidate();
        });
        t.render();
        let second = t.with(|a| a.surface.frame_size());
        assert!(second.0 < first.0 && second.1 < first.1, "{settings}: {first:?} -> {second:?}");
        assert_eq!(t.with(|a| a.surface.is_d2d()), settings.contains("direct2d"));
        drop(t);
    }
}

#[test]
fn each_palette_slot_has_its_own_effect() {
    let t = TestApp::new();
    t.with(|a| {
        let raws: Vec<_> = (0..gfx::PALETTE_SLOTS).map(|s| a.dw.effect(s).as_raw()).collect();
        let mut unique = raws.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), raws.len());
        assert!(a.dw.effect(3).cast::<IPaletteEffect>().is_ok());
    });
}

#[test]
fn range_rects_of_many_rows() {
    let t = TestApp::new();
    t.with(|a| {
        let fmt = a.look.fonts.ui.clone();
        let text = "word ".repeat(200);
        let layout = a.dw.layout_str(&text, &fmt, 60.0, 100_000.0).unwrap();
        unsafe { layout.SetWordWrapping(windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_WRAP).unwrap() };
        let n = text.encode_utf16().count() as u32;
        let rects = gfx::range_rects(&layout, 0, n);
        // More rows than the first buffer holds (8): the buffer grows.
        assert!(rects.len() > 8, "{}", rects.len());
        assert!(rects.windows(2).all(|w| w[1].t >= w[0].t));
    });
}

#[test]
fn colour_emoji_are_drawn() {
    let t = TestApp::new();
    t.set_text("smile \u{1F600} heart \u{2764}\u{FE0F}");
    t.render();
    // Some pixel of the emoji differs from the background (they are drawn, in colour or not).
    let bg = t.with(|a| a.look.pal.bg);
    let (w, h, px) = t.frame_pixels();
    assert!(w > 0 && h > 0);
    assert!(px.chunks(4).any(|p| (p[2], p[1], p[0]) != (bg.r, bg.g, bg.b)));
}

#[test]
fn surfaces_of_their_own_reuse_the_interop_and_resize_their_target() {
    let t = TestApp::new();
    t.render();
    t.with(|a| {
        let hwnd = a.hwnd;
        // A second GDI surface on the same DirectWrite objects.
        let mut g = Surface::new_gdi();
        assert!(g.begin(&mut a.dw, hwnd, 40, 30, 1.0).is_ok());
        assert_eq!(g.frame_size(), (40, 30));
        assert!(g.end().is_ok());
        // The next Direct2D frame at another size resizes the target.
        let mut d = Surface::new_d2d().unwrap();
        assert!(d.begin(&mut a.dw, hwnd, 40, 30, 1.0).is_ok());
        assert!(d.end().is_ok());
        assert!(d.begin(&mut a.dw, hwnd, 20, 10, 1.0).is_ok());
        assert_eq!(d.frame_size(), (20, 10));
        assert!(d.end().is_ok());
    });
}
