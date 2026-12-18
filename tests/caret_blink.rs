//! Caret blinking rules, without a window: input shows the caret and starts the timer once,
//! ticks toggle it, and blinking stops (caret on) after a pause in input or without focus.

use lightpad::app::caret_blink::{BLINK_STOP_MS, CaretBlink};
use std::time::{Duration, Instant};

#[test]
fn input_shows_the_caret_and_starts_the_timer_once() {
    let mut c = CaretBlink::default();
    let t0 = Instant::now();
    c.on = false;
    assert!(c.input(t0, true), "the timer starts");
    assert!(c.on && c.blinking);
    c.on = false;
    assert!(!c.input(t0, true), "already blinking");
    assert!(c.on);
}

#[test]
fn input_without_blinking_keeps_the_caret_still() {
    let mut c = CaretBlink::default();
    assert!(!c.input(Instant::now(), false));
    assert!(c.on && !c.blinking);
}

#[test]
fn ticks_toggle_the_caret_until_input_pauses() {
    let mut c = CaretBlink::default();
    let t0 = Instant::now();
    c.input(t0, true);
    assert!(c.tick(t0 + Duration::from_millis(500), true));
    assert!(!c.on);
    assert!(c.tick(t0 + Duration::from_millis(1000), true));
    assert!(c.on);
    // Hidden at the moment blinking stops: the caret comes back on.
    assert!(c.tick(t0 + Duration::from_millis(1500), true));
    assert!(!c.on);
    let late = t0 + Duration::from_millis(BLINK_STOP_MS as u64 + 1);
    assert!(!c.tick(late, true));
    assert!(c.on && !c.blinking);
}

#[test]
fn losing_focus_stops_blinking() {
    let mut c = CaretBlink::default();
    let t0 = Instant::now();
    c.input(t0, true);
    c.on = false;
    assert!(!c.tick(t0, false));
    assert!(c.on && !c.blinking);
}
