//! Detecting a file's encoding and line endings.

use super::{Encoding, LineEnding};

use ropey::Rope;

/// The most common line ending in the first lines of `rope`, or `None` without line breaks.
pub fn detect_line_ending(rope: &Rope) -> Option<LineEnding> {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let mut prev_cr = false;
    let mut seen = 0usize;
    'outer: for chunk in rope.chunks() {
        for b in chunk.bytes() {
            match b {
                b'\n' => {
                    if prev_cr {
                        crlf += 1;
                        cr -= 1;
                    } else {
                        lf += 1;
                    }
                    prev_cr = false;
                    seen += 1;
                }
                b'\r' => {
                    cr += 1;
                    prev_cr = true;
                    seen += 1;
                }
                _ => prev_cr = false,
            }
            if seen > 20_000 {
                break 'outer;
            }
        }
    }
    if crlf + lf + cr == 0 {
        return None;
    }
    Some(if crlf >= lf && crlf >= cr {
        LineEnding::CrLf
    } else if lf >= cr {
        LineEnding::Lf
    } else {
        LineEnding::Cr
    })
}

/// Detects the encoding from a BOM or the first bytes of the file. Does not validate UTF-8.
pub fn sniff(prefix: &[u8]) -> Encoding {
    if prefix.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Encoding::Utf8Bom;
    }
    if prefix.starts_with(&[0xFF, 0xFE]) {
        return Encoding::Utf16LeBom;
    }
    if prefix.starts_with(&[0xFE, 0xFF]) {
        return Encoding::Utf16BeBom;
    }
    // BOM-less UTF-16: many zero bytes on one side of each pair (mostly ASCII text).
    let n = prefix.len().min(4096) & !1;
    if n >= 4 {
        let (mut even, mut odd) = (0usize, 0usize);
        for i in (0..n).step_by(2) {
            if prefix[i] == 0 {
                even += 1;
            }
            if prefix[i + 1] == 0 {
                odd += 1;
            }
        }
        let pairs = n / 2;
        if odd * 10 >= pairs * 4 && even * 10 < pairs {
            return Encoding::Utf16Le;
        }
        if even * 10 >= pairs * 4 && odd * 10 < pairs {
            return Encoding::Utf16Be;
        }
    }
    Encoding::Utf8
}
