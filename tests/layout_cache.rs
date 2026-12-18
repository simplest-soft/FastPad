//! The cache of small UI layouts: hits return the same layout, and it starts over when the
//! fonts change or it is full.

use lightpad::app::paint::LayoutCache;
use lightpad::ui::gfx::Dw;
use windows::core::Interface;

#[test]
fn hits_reuse_layouts_until_fonts_change_or_the_cache_is_full() {
    let dw = Dw::new().unwrap();
    let fmt = dw.text_format("Segoe UI", "Tahoma", 12.0, false, false).unwrap();
    let make = |t: &str| dw.layout_str(t, &fmt, 100.0, 100.0).ok();
    let key = |t: &str| (fmt.as_raw() as usize, 100f32.to_bits(), t.to_string());
    let mut c = LayoutCache::default();
    let a = c.get_or_make(1, key("a"), || make("a")).unwrap();
    let again = c.get_or_make(1, key("a"), || panic!("not cached")).unwrap();
    assert_eq!(a.as_raw(), again.as_raw());
    // A failed layout is not cached.
    assert!(c.get_or_make(1, key("x"), || None).is_none());
    assert_eq!(c.map.len(), 1);
    // New fonts: everything goes.
    let b = c.get_or_make(2, key("a"), || make("a")).unwrap();
    assert_ne!(a.as_raw(), b.as_raw());
    assert_eq!((c.map.len(), c.gen_), (1, 2));
    // Full: starts over.
    for i in 0..=LayoutCache::MAX {
        c.get_or_make(2, key(&i.to_string()), || make("n"));
    }
    assert!(c.map.len() < 3, "{}", c.map.len());
    assert!(!c.map.contains_key(&key("a")));
}
