//! Core benchmarks: `cargo bench --bench core [-- --json <file>]`.
//!
//! Measures the targets from the specification on generated data in a temporary folder:
//! open and save of a 100 MB file, regex find-all on it, a 200k x 200k line diff, and
//! recovery checkpoints (snapshot and journal append). Each case runs several times and
//! the median is reported.

use lightpad::app::work::find_all_job;
use lightpad::diff::{DiffOptions, diff_lines};
use lightpad::document::Document;
use lightpad::editor::JournalOp;
use lightpad::encoding::{Encoding, LineEnding};
use lightpad::recovery::RecoveryStore;
use lightpad::search::{SearchOptions, Searcher};
use std::time::Instant;

struct Case {
    name: &'static str,
    target_ms: f64,
    samples: Vec<f64>,
}

impl Case {
    fn median(&self) -> f64 {
        let mut s = self.samples.clone();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        s[s.len() / 2]
    }
}

fn time<R>(f: impl FnOnce() -> R) -> (f64, R) {
    let t = Instant::now();
    let r = f();
    (t.elapsed().as_secs_f64() * 1000.0, r)
}

/// ~100 MB of varied text lines.
fn make_text(bytes: usize) -> String {
    let words = ["alpha", "beta", "gamma", "delta", "error", "warning", "info", "value", "count", "result", "the", "quick", "brown", "fox"];
    let mut s = String::with_capacity(bytes + 200);
    let mut i: u64 = 1;
    while s.len() < bytes {
        i = i.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let n = 6 + (i >> 60) as usize;
        s.push_str(&format!("{:08} ", i % 100_000_000));
        for k in 0..n {
            s.push_str(words[((i >> (k * 4)) & 0xF) as usize % words.len()]);
            s.push(' ');
        }
        s.push_str("id=");
        s.push_str(&(i % 9973).to_string());
        s.push('\n');
    }
    s
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let json_out = args.iter().position(|a| a == "--json").and_then(|i| args.get(i + 1)).cloned();
    let quick = args.iter().any(|a| a == "--quick");
    let runs = if quick { 1 } else { 5 };
    let size = if quick { 10 << 20 } else { 100 << 20 };

    let dir = std::env::temp_dir().join(format!("lightpad-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let big = dir.join("big.txt");
    let text = make_text(size);
    std::fs::write(&big, &text).unwrap();
    let mb = text.len() as f64 / (1 << 20) as f64;
    println!("Lightpad core benchmarks ({mb:.0} MB file, {runs} runs, median)");

    let mut cases = [
        Case { name: "open_100mb", target_ms: 80.0, samples: vec![] },
        Case { name: "save_100mb", target_ms: 110.0, samples: vec![] },
        Case { name: "regex_find_all_100mb", target_ms: 150.0, samples: vec![] },
        Case { name: "diff_200k_lines", target_ms: 40.0, samples: vec![] },
        Case { name: "checkpoint_journal", target_ms: 1.0, samples: vec![] },
        Case { name: "checkpoint_snapshot_1mb", target_ms: 5.0, samples: vec![] },
    ];

    // Open (read + decode into a rope, detect line endings).
    let mut doc = None;
    for _ in 0..runs {
        let (ms, d) = time(|| Document::open(1, &big, None, LineEnding::CrLf).unwrap());
        cases[0].samples.push(ms);
        doc = Some(d);
    }
    let mut doc = doc.unwrap();

    // Save (encode + atomic write).
    let out = dir.join("saved.txt");
    for _ in 0..runs {
        let (ms, r) = time(|| doc.save_to(&out));
        r.unwrap();
        cases[1].samples.push(ms);
    }

    // Regex find-all on the whole document (what the background job does).
    let s = Searcher::new(&SearchOptions { query: r"error \w+ id=99\d\d".into(), regex: true, ..Default::default() }).unwrap();
    let mut found = 0;
    for _ in 0..runs {
        let rope = doc.editor.rope.clone();
        let (ms, r) = time(|| find_all_job(rope, s.clone(), 1, 0, 0, 200_000));
        if let lightpad::app::work::WorkResult::Matches { ranges, .. } = r {
            found = ranges.len();
        }
        cases[2].samples.push(ms);
    }
    println!("  (regex found {found} matches)");

    // Diff: 200k lines against a copy with scattered edits.
    let left: Vec<String> = text.lines().take(200_000).map(|l| l.to_string()).collect();
    let mut right = left.clone();
    for i in (0..right.len()).step_by(997) {
        right[i].push_str(" changed");
    }
    for i in (500..right.len()).step_by(5003).rev() {
        right.insert(i, "inserted line".into());
    }
    let lr: Vec<&str> = left.iter().map(|s| s.as_str()).collect();
    let rr: Vec<&str> = right.iter().map(|s| s.as_str()).collect();
    let mut hunks = 0;
    for _ in 0..runs {
        let (ms, h) = time(|| diff_lines(&lr, &rr, DiffOptions::default()));
        hunks = h.len();
        cases[3].samples.push(ms);
    }
    println!("  (diff found {hunks} hunks)");

    // Recovery: journal append of a typical keystroke batch, and a 1 MB snapshot.
    let mut store = RecoveryStore::open(&dir.join("recovery")).unwrap();
    let small = ropey::Rope::from_str(&text[..1 << 20]);
    store.write_snapshot(7, &small).unwrap();
    for k in 0..(runs * 20) {
        let ops = vec![JournalOp { pos: k, del: 0, text: "x".into() }];
        let (ms, r) = time(|| store.append(7, &ops));
        r.unwrap();
        cases[4].samples.push(ms);
    }
    for _ in 0..runs {
        let (ms, r) = time(|| store.write_snapshot(8, &small));
        r.unwrap();
        cases[5].samples.push(ms);
    }
    drop(store);
    doc.editor.reset(ropey::Rope::new());
    let _ = std::fs::remove_dir_all(&dir);

    let mut json = String::from("{\n");
    for (i, c) in cases.iter().enumerate() {
        let m = c.median();
        let ok = if m <= c.target_ms * 1.5 { "ok" } else { "SLOW" };
        println!("{:<26} {:>9.2} ms   (target ~{} ms)  {ok}", c.name, m, c.target_ms);
        json.push_str(&format!("  \"{}\": {{ \"median_ms\": {:.3}, \"target_ms\": {} }}{}\n", c.name, m, c.target_ms, if i + 1 < cases.len() { "," } else { "" }));
    }
    json.push('}');
    if let Some(p) = json_out {
        std::fs::write(&p, json).unwrap();
        println!("written {p}");
    }
    let _ = Encoding::Utf8;
}
