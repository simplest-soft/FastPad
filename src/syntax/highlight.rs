//! The incremental highlighter: line states cached at checkpoints.

use super::{CHECKPOINT, Lang, MAX_COLORED_LINE, Span, lex_line};

use ropey::Rope;

/// Incremental state cache for one document.
pub struct Highlighter {
    pub lang: Lang,
    /// `states[i]` = lexer state at the start of line `i * CHECKPOINT`.
    states: Vec<u8>,
    /// Number of leading entries of `states` that are valid.
    valid: usize,
    pub spans_buf: Vec<Span>,
}

impl Highlighter {
    pub fn new(lang: Lang) -> Self {
        Highlighter { lang, states: vec![0], valid: 1, spans_buf: Vec::new() }
    }

    pub fn set_lang(&mut self, lang: Lang) {
        if lang != self.lang {
            self.lang = lang;
            self.invalidate_from(0);
        }
    }

    /// Marks states after `line` invalid.
    pub fn invalidate_from(&mut self, line: usize) {
        let cp = line / CHECKPOINT + 1;
        self.valid = self.valid.min(cp).max(1);
        self.states.truncate(self.valid);
    }

    /// Number of lines whose start state is known without scanning.
    pub fn valid_lines(&self) -> usize {
        (self.valid - 1) * CHECKPOINT
    }

    /// Advances the cached states towards `target_line`, spending at most `budget_bytes`.
    /// Returns true when the state at `target_line`'s checkpoint is available.
    pub fn catch_up(&mut self, rope: &Rope, target_line: usize, budget_bytes: usize) -> bool {
        let target_cp = target_line / CHECKPOINT;
        let mut spent = 0usize;
        let mut buf = String::new();
        let mut spans = Vec::new();
        while self.valid <= target_cp {
            let cp = self.valid - 1;
            let mut state = self.states[cp];
            let start = cp * CHECKPOINT;
            let end = (start + CHECKPOINT).min(rope.len_lines());
            if start >= rope.len_lines() {
                return true;
            }
            for line in start..end {
                let l = rope.line(line);
                spent += l.len_bytes();
                state = self.state_after(l, state, &mut buf, &mut spans);
            }
            self.states.push(state);
            self.valid += 1;
            if spent >= budget_bytes && self.valid <= target_cp {
                return false;
            }
        }
        true
    }

    fn state_after(&self, l: ropey::RopeSlice, state: u8, buf: &mut String, spans: &mut Vec<Span>) -> u8 {
        if l.len_chars() > MAX_COLORED_LINE {
            return state;
        }
        buf.clear();
        for c in l.chunks() {
            buf.push_str(c);
        }
        let t = buf.trim_end_matches(['\r', '\n']);
        spans.clear();
        lex_line(self.lang, t, state, spans)
    }

    /// Start state of `line`, if known (scans from the nearest checkpoint).
    pub fn state_at(&mut self, rope: &Rope, line: usize) -> Option<u8> {
        let cp = line / CHECKPOINT;
        if cp >= self.valid {
            return None;
        }
        let mut state = self.states[cp];
        let mut buf = String::new();
        let mut spans = Vec::new();
        for l in cp * CHECKPOINT..line.min(rope.len_lines()) {
            state = self.state_after(rope.line(l), state, &mut buf, &mut spans);
        }
        Some(state)
    }

    /// Spans for consecutive lines starting at `first` (with known start state `state`).
    pub fn highlight_lines(&self, lines: &[&str], mut state: u8) -> Vec<Vec<Span>> {
        let mut out = Vec::with_capacity(lines.len());
        for l in lines {
            let mut spans = Vec::new();
            if l.len() <= MAX_COLORED_LINE * 4 && l.chars().count() <= MAX_COLORED_LINE {
                state = lex_line(self.lang, l, state, &mut spans);
            }
            out.push(spans);
        }
        out
    }
}
