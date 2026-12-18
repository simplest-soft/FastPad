//! `--bench-startup` and `--bench-interaction`: measure inside the real app and write JSON.

use super::{App, StartupTimes};
use crate::platform;
use std::path::PathBuf;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const TIMER_BENCH: usize = 50;
/// Time for pending paints to finish before the idle window starts.
pub const SETTLE_MS: u32 = 300;
pub const IDLE_WINDOW_MS: u32 = 3000;

#[derive(Default)]
pub struct BenchState {
    pub startup_out: Option<PathBuf>,
    pub interaction_out: Option<PathBuf>,
    pub phase: u32,
    pub idle_cpu_start: f64,
    pub idle_cycles_start: u64,
    pub idle_ui_cycles_start: u64,
    pub cycles_per_ms: f64,
    pub idle_wall_start: Option<Instant>,
    pub result: Option<InteractionResult>,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct InteractionResult {
    pub keystrokes: usize,
    pub keystroke_p50_ms: f64,
    pub keystroke_p95_ms: f64,
    pub keystroke_max_ms: f64,
    pub caret_move_p50_ms: f64,
    pub caret_move_p95_ms: f64,
    pub scroll_p50_ms: f64,
    /// A regular checkpoint (journal append, on the persistence thread).
    pub checkpoint_ms: f64,
    /// Its cost on the UI thread (collecting the edits).
    pub checkpoint_ui_ms: f64,
    /// The document's first checkpoint (full snapshot).
    pub first_snapshot_ms: f64,
    pub idle_cpu_ms: f64,
    /// Of which the UI thread (the rest: worker and system threads of the process).
    pub idle_ui_thread_ms: f64,
    pub idle_window_ms: u32,
    pub private_bytes: usize,
    pub renderer: String,
}

fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let i = ((v.len() as f64 - 1.0) * p).round() as usize;
    v[i]
}

impl App {
    /// Called once the window is shown and the session is restored.
    pub fn bench_after_startup(&mut self, times: StartupTimes) {
        if let Some(out) = self.bench.startup_out.take() {
            let mut t = times;
            t.private_bytes = platform::private_memory();
            if let Ok(json) = serde_json::to_string_pretty(&t) {
                let _ = std::fs::write(&out, json);
            }
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return;
        }
        if self.bench.interaction_out.is_some() {
            self.run_interaction_bench();
        }
    }

    fn timed<F: FnMut(&mut App)>(&mut self, mut f: F) -> f64 {
        let t = Instant::now();
        f(self);
        self.render();
        t.elapsed().as_secs_f64() * 1000.0
    }

    /// Typing, caret movement and scrolling latencies (input handling plus a full frame).
    fn run_interaction_bench(&mut self) {
        self.open_bench_document();
        let mut keys = self.time_typing();
        let mut moves = self.time_caret_moves();
        let mut scrolls: Vec<f64> = (0..100).map(|_| self.timed(|a| a.scroll_by_lines(3.0))).collect();
        // Recovery: the document's first checkpoint is a full snapshot; later ones append the
        // edits to the journal (the regular case, measured after typing a few more keys).
        let (snapshot_ms, _) = self.timed_checkpoint();
        for c in "abc".encode_utf16() {
            self.on_char(c);
        }
        let (checkpoint_ms, checkpoint_ui_ms) = self.timed_checkpoint();
        self.render();
        let max = keys.iter().cloned().fold(0.0, f64::max);
        self.bench.result = Some(InteractionResult {
            keystrokes: keys.len(),
            keystroke_p50_ms: percentile(&mut keys, 0.5),
            keystroke_p95_ms: percentile(&mut keys, 0.95),
            keystroke_max_ms: max,
            caret_move_p50_ms: percentile(&mut moves, 0.5),
            caret_move_p95_ms: percentile(&mut moves, 0.95),
            scroll_p50_ms: percentile(&mut scrolls, 0.5),
            checkpoint_ms,
            checkpoint_ui_ms,
            first_snapshot_ms: snapshot_ms,
            idle_window_ms: IDLE_WINDOW_MS,
            renderer: if self.surface.is_d2d() { "direct2d".into() } else { "gdi".into() },
            ..Default::default()
        });
        // Idle phase: the caret keeps blinking; measure CPU while the message loop idles.
        // First let the repaint queued by the last steps happen (phase 1, settling).
        self.reset_blink();
        self.bench.phase = 1;
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_BENCH, SETTLE_MS, None);
        }
    }

    /// A highlighted Rust document with some content to scroll through, caret at the start.
    fn open_bench_document(&mut self) {
        let i = self.new_tab();
        let mut body = String::new();
        for n in 0..5000 {
            body.push_str(&format!("fn line_{n}(x: u32) -> u32 {{ x * {n} + 1 }} // a comment with some words\r\n"));
        }
        let d = self.ws.docs.get_mut(i).unwrap();
        d.editor.insert(&body);
        d.language = Some("rust".into());
        self.ensure_highlighter(i);
        self.ws.docs.get_mut(i).unwrap().editor.set_caret(0);
        self.after_edit();
        self.render();
    }

    fn time_typing(&mut self) -> Vec<f64> {
        let text = "let value = compute(alpha, beta) + 42; ";
        (0..400)
            .map(|k| {
                let c = text.as_bytes()[k % text.len()] as u16;
                self.timed(|a| a.on_char(c))
            })
            .collect()
    }

    /// Alternating Down and Right.
    fn time_caret_moves(&mut self) -> Vec<f64> {
        (0..200)
            .map(|k| {
                let vk = if k % 2 == 0 { 0x28 } else { 0x27 };
                self.timed(|a| {
                    a.on_key_down(vk, false, false, false);
                })
            })
            .collect()
    }

    /// (time until written, time on the UI thread) of one checkpoint of every document.
    fn timed_checkpoint(&mut self) -> (f64, f64) {
        self.persist.last_checkpoint_us = 0;
        let t = Instant::now();
        self.checkpoint_all();
        let ui_ms = t.elapsed().as_secs_f64() * 1000.0;
        self.persist.flush();
        let flush_ms = t.elapsed().as_secs_f64() * 1000.0;
        self.handle_persist_events();
        let written_ms = if self.persist.last_checkpoint_us > 0 { self.persist.last_checkpoint_us as f64 / 1000.0 } else { flush_ms };
        (written_ms, ui_ms)
    }

    fn start_idle_window(&mut self) {
        self.bench.cycles_per_ms = platform::cycles_per_ms(20);
        self.bench.idle_cpu_start = platform::cpu_time_ms();
        self.bench.idle_cycles_start = platform::cpu_cycles();
        self.bench.idle_ui_cycles_start = platform::thread_cycles();
        self.bench.idle_wall_start = Some(Instant::now());
        self.bench.phase = 3;
        unsafe {
            SetTimer(Some(self.hwnd), TIMER_BENCH, IDLE_WINDOW_MS, None);
        }
    }

    pub fn on_bench_timer(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_BENCH);
        }
        if self.bench.phase == 1 {
            self.start_idle_window();
            return;
        }
        if self.bench.phase != 3 {
            return;
        }
        // The bench timer itself costs a few microseconds; anything more is idle work.
        // Exact cycle counts (GetProcessTimes charges whole 15.6 ms ticks to whichever thread
        // happens to run at a tick, so microseconds of work can show up as 15.6 ms).
        let cycles = platform::cpu_cycles().saturating_sub(self.bench.idle_cycles_start);
        let cpu = if self.bench.cycles_per_ms > 0.0 { cycles as f64 / self.bench.cycles_per_ms } else { platform::cpu_time_ms() - self.bench.idle_cpu_start };
        let mut r = self.bench.result.take().unwrap_or_default();
        r.idle_cpu_ms = cpu;
        if self.bench.cycles_per_ms > 0.0 {
            r.idle_ui_thread_ms = platform::thread_cycles().saturating_sub(self.bench.idle_ui_cycles_start) as f64 / self.bench.cycles_per_ms;
        }
        r.private_bytes = platform::private_memory();
        if let Some(out) = self.bench.interaction_out.take()
            && let Ok(json) = serde_json::to_string_pretty(&r)
        {
            let _ = std::fs::write(out, json);
        }
        // Leave nothing behind: the bench tab is discarded.
        let a = self.ws.docs.active();
        let d = self.ws.docs.get_mut(a).unwrap();
        d.saved_state = d.editor.state_id();
        self.bench.phase = 2;
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}
