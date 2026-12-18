//! Caret blinking: whether the caret is drawn, and when blinking stops. Pure timing rules; the
//! app owns the Win32 timer and asks this what to do with it.

use std::time::Instant;

/// Blinking stops this long after the last input (the caret then stays on).
pub const BLINK_STOP_MS: u128 = 10_000;

#[derive(Clone, Debug)]
pub struct CaretBlink {
    /// The caret is drawn (it is hidden half of each blink).
    pub on: bool,
    /// The blink timer is running.
    pub blinking: bool,
    /// When the user last typed or moved the caret.
    pub last_input: Instant,
}

impl Default for CaretBlink {
    fn default() -> Self {
        CaretBlink { on: true, blinking: false, last_input: Instant::now() }
    }
}

impl CaretBlink {
    /// Input happened: the caret shows at once. Returns true when the blink timer must start
    /// (`can_blink`: blinking is enabled and the window has focus).
    pub fn input(&mut self, now: Instant, can_blink: bool) -> bool {
        self.last_input = now;
        self.on = true;
        if can_blink && !self.blinking {
            self.blinking = true;
            return true;
        }
        false
    }

    /// Stops blinking; the caret stays on.
    pub fn stop(&mut self) {
        self.blinking = false;
        self.on = true;
    }

    /// A blink timer tick. Returns false when blinking must stop instead (no input for a while,
    /// or the window lost focus): the caret is then left on.
    pub fn tick(&mut self, now: Instant, focused: bool) -> bool {
        if now.duration_since(self.last_input).as_millis() > BLINK_STOP_MS || !focused {
            self.stop();
            return false;
        }
        self.on = !self.on;
        true
    }
}
