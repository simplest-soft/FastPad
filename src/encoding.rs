//! Text encodings: detection, streaming decode into a rope, and encoding for saving.
//!
//! Supported: UTF-8 (with or without BOM), UTF-16 LE/BE (with or without BOM, sniffed) and a
//! Windows-1252 fallback that maps every byte to a char, so any file round-trips losslessly.
//! Line endings are kept exactly as they are in the rope.

use ropey::{Rope, RopeBuilder};
use std::io::{self, Read, Write};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16LeBom,
    Utf16Be,
    Utf16BeBom,
    Windows1252,
}

pub const ALL_ENCODINGS: [Encoding; 7] =
    [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16LeBom, Encoding::Utf16BeBom, Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Windows1252];

impl Encoding {
    pub fn name(self) -> &'static str {
        match self {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16LeBom => "UTF-16 LE BOM",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Utf16BeBom => "UTF-16 BE BOM",
            Encoding::Windows1252 => "Windows-1252",
        }
    }

    /// Parses a name as used in settings (case and punctuation insensitive).
    pub fn parse(s: &str) -> Option<Encoding> {
        let k: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        Some(match k.as_str() {
            "utf8" => Encoding::Utf8,
            "utf8bom" | "utf8sig" => Encoding::Utf8Bom,
            "utf16le" => Encoding::Utf16Le,
            "utf16lebom" | "utf16" | "unicode" => Encoding::Utf16LeBom,
            "utf16be" => Encoding::Utf16Be,
            "utf16bebom" => Encoding::Utf16BeBom,
            "windows1252" | "cp1252" | "ansi" | "latin1" => Encoding::Windows1252,
            _ => return None,
        })
    }

    pub fn bom(self) -> &'static [u8] {
        match self {
            Encoding::Utf8Bom => &[0xEF, 0xBB, 0xBF],
            Encoding::Utf16LeBom => &[0xFF, 0xFE],
            Encoding::Utf16BeBom => &[0xFE, 0xFF],
            _ => &[],
        }
    }

    fn big_endian(self) -> bool {
        matches!(self, Encoding::Utf16Be | Encoding::Utf16BeBom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LineEnding {
    CrLf,
    Lf,
    Cr,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::CrLf => "\r\n",
            LineEnding::Lf => "\n",
            LineEnding::Cr => "\r",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            LineEnding::CrLf => "CRLF",
            LineEnding::Lf => "LF",
            LineEnding::Cr => "CR",
        }
    }
    pub fn parse(s: &str) -> Option<LineEnding> {
        match s.to_ascii_lowercase().as_str() {
            "crlf" | "windows" | "\r\n" => Some(LineEnding::CrLf),
            "lf" | "unix" | "\n" => Some(LineEnding::Lf),
            "cr" | "mac" | "\r" => Some(LineEnding::Cr),
            _ => None,
        }
    }
}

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

/// Windows-1252 bytes 0x80..=0x9F. Undefined bytes map to the C1 control of the same value.
const CP1252_HIGH: [char; 32] = [
    '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}',
    '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
    '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
];

pub fn cp1252_decode_byte(b: u8) -> char {
    if (0x80..0xA0).contains(&b) { CP1252_HIGH[(b - 0x80) as usize] } else { b as char }
}

pub fn cp1252_encode_char(c: char) -> Option<u8> {
    let u = c as u32;
    if u < 0x80 || (0xA0..=0xFF).contains(&u) {
        return Some(u as u8);
    }
    CP1252_HIGH.iter().position(|&h| h == c).map(|i| 0x80 + i as u8)
}

/// Incremental decoder that carries partial sequences across chunk boundaries.
pub struct Decoder {
    enc: Encoding,
    pending: Vec<u8>,
    high_surrogate: Option<u16>,
    skip_bom: bool,
    buf: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidUtf8;

impl Decoder {
    pub fn new(enc: Encoding) -> Self {
        Decoder { enc, pending: Vec::new(), high_surrogate: None, skip_bom: true, buf: String::new() }
    }

    /// Decodes a chunk; returns the decoded text. UTF-8 errors are reported.
    pub fn push(&mut self, input: &[u8], last: bool) -> Result<&str, InvalidUtf8> {
        self.buf.clear();
        let joined: Vec<u8>;
        let mut bytes: &[u8] = input;
        if !self.pending.is_empty() {
            let mut v = std::mem::take(&mut self.pending);
            v.extend_from_slice(input);
            joined = v;
            bytes = &joined;
        }
        if self.skip_bom {
            let bom = self.enc.bom();
            if bytes.len() < bom.len() && !last && bom.starts_with(bytes) {
                self.pending = bytes.to_vec();
                return Ok(&self.buf);
            }
            if !bom.is_empty() && bytes.starts_with(bom) {
                bytes = &bytes[bom.len()..];
            }
            self.skip_bom = false;
        }
        match self.enc {
            Encoding::Utf8 | Encoding::Utf8Bom => match std::str::from_utf8(bytes) {
                Ok(s) => self.buf.push_str(s),
                Err(e) => {
                    if e.error_len().is_some() || last {
                        return Err(InvalidUtf8);
                    }
                    let ok = e.valid_up_to();
                    // SAFETY-free: the prefix is valid by construction.
                    self.buf.push_str(std::str::from_utf8(&bytes[..ok]).unwrap());
                    self.pending = bytes[ok..].to_vec();
                }
            },
            Encoding::Windows1252 => {
                self.buf.reserve(bytes.len());
                self.buf.extend(bytes.iter().map(|&b| cp1252_decode_byte(b)));
            }
            _ => {
                let be = self.enc.big_endian();
                let even = bytes.len() & !1;
                self.buf.reserve(even / 2);
                for &pair in bytes[..even].as_chunks::<2>().0 {
                    let u = if be { u16::from_be_bytes(pair) } else { u16::from_le_bytes(pair) };
                    match (self.high_surrogate.take(), u) {
                        (Some(h), 0xDC00..=0xDFFF) => {
                            let c = 0x10000 + (((h as u32) - 0xD800) << 10) + ((u as u32) - 0xDC00);
                            self.buf.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                        }
                        (h, 0xD800..=0xDBFF) => {
                            if h.is_some() {
                                self.buf.push('\u{FFFD}');
                            }
                            self.high_surrogate = Some(u);
                        }
                        (h, _) => {
                            if h.is_some() {
                                self.buf.push('\u{FFFD}');
                            }
                            self.buf.push(char::from_u32(u as u32).unwrap_or('\u{FFFD}'));
                        }
                    }
                }
                if even < bytes.len() {
                    if last {
                        self.buf.push('\u{FFFD}');
                    } else {
                        self.pending = bytes[even..].to_vec();
                    }
                }
                if last && self.high_surrogate.take().is_some() {
                    self.buf.push('\u{FFFD}');
                }
            }
        }
        Ok(&self.buf)
    }
}

/// Decodes all of `bytes` with `enc`.
pub fn decode(bytes: &[u8], enc: Encoding) -> Result<Rope, InvalidUtf8> {
    decode_reader(&mut io::Cursor::new(bytes), enc).map_err(|_| InvalidUtf8)
}

const CHUNK: usize = 1 << 20;

/// Streams a reader into a rope with `enc`. UTF-8 errors come back as `InvalidData`.
pub fn decode_reader<R: Read>(r: &mut R, enc: Encoding) -> io::Result<Rope> {
    let mut dec = Decoder::new(enc);
    let mut builder = RopeBuilder::new();
    let mut buf = vec![0u8; CHUNK];
    let mut filled = 0usize;
    loop {
        let n = r.read(&mut buf[filled..])?;
        filled += n;
        let eof = n == 0;
        if filled == buf.len() || eof {
            let text = dec.push(&buf[..filled], eof).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid UTF-8"))?;
            builder.append(text);
            filled = 0;
        }
        if eof {
            break;
        }
    }
    Ok(builder.finish())
}

/// Result of loading bytes: the text and the detected encoding.
pub struct Decoded {
    pub rope: Rope,
    pub encoding: Encoding,
}

/// Detects the encoding of `bytes` and decodes them (UTF-8, falling back to Windows-1252).
pub fn decode_auto(bytes: &[u8]) -> Decoded {
    let enc = sniff(bytes);
    match decode(bytes, enc) {
        Ok(rope) => Decoded { rope, encoding: enc },
        Err(_) => Decoded { rope: decode(bytes, Encoding::Windows1252).unwrap(), encoding: Encoding::Windows1252 },
    }
}

/// Loads a file, detecting its encoding unless `forced` is given.
pub fn read_file(path: &std::path::Path, forced: Option<Encoding>) -> io::Result<Decoded> {
    let mut f = std::fs::File::open(path)?;
    let mut prefix = [0u8; 4096];
    let mut n = 0;
    while n < prefix.len() {
        let k = f.read(&mut prefix[n..])?;
        if k == 0 {
            break;
        }
        n += k;
    }
    let enc = forced.unwrap_or_else(|| sniff(&prefix[..n]));
    if matches!(enc, Encoding::Utf8 | Encoding::Utf8Bom) {
        // Fast path: one read, one validation pass, rope built in parallel pieces.
        let size = f.metadata().map(|m| m.len() as usize).unwrap_or(0);
        let mut bytes = Vec::with_capacity(size.max(n) + 1);
        bytes.extend_from_slice(&prefix[..n]);
        f.read_to_end(&mut bytes)?;
        let body = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&bytes);
        if let Some(rope) = rope_from_utf8_parallel(body) {
            return Ok(Decoded { rope, encoding: enc });
        }
        if forced.is_none() {
            // Windows-1252 maps every byte, so this cannot fail.
            let rope = decode(&bytes, Encoding::Windows1252).unwrap_or_default();
            return Ok(Decoded { rope, encoding: Encoding::Windows1252 });
        }
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid UTF-8"));
    }
    // UTF-16 and Windows-1252 decode any bytes (bad sequences become U+FFFD).
    let mut reader = io::Cursor::new(prefix[..n].to_vec()).chain(io::BufReader::with_capacity(CHUNK, &mut f));
    let rope = decode_reader(&mut reader, enc)?;
    Ok(Decoded { rope, encoding: enc })
}

/// Validates UTF-8 and builds a rope on several threads, joining the pieces (O(log n) each).
/// Pieces are split after a '\n' byte: it never occurs inside a multi-byte sequence, and a
/// CRLF pair is never cut in two. Returns `None` for invalid UTF-8.
pub fn rope_from_utf8_parallel(bytes: &[u8]) -> Option<Rope> {
    const MIN_PIECE: usize = 4 << 20;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(8);
    if bytes.len() < 2 * MIN_PIECE || threads < 2 {
        return std::str::from_utf8(bytes).ok().map(Rope::from_str);
    }
    let pieces = threads.min(bytes.len() / MIN_PIECE);
    let mut cuts = vec![0usize];
    for k in 1..pieces {
        let target = bytes.len() * k / pieces;
        let cut = bytes[target..].iter().position(|&c| c == b'\n').map(|p| target + p + 1).unwrap_or(bytes.len());
        if cut > *cuts.last().unwrap() && cut < bytes.len() {
            cuts.push(cut);
        }
    }
    cuts.push(bytes.len());
    let ropes: Vec<Option<Rope>> = std::thread::scope(|s| {
        let handles: Vec<_> = cuts.windows(2).map(|w| s.spawn(move || std::str::from_utf8(&bytes[w[0]..w[1]]).ok().map(Rope::from_str))).collect();
        handles.into_iter().map(|h| h.join().expect("rope builder thread")).collect()
    });
    let mut it = ropes.into_iter();
    let mut rope = it.next()??;
    for r in it {
        rope.append(r?);
    }
    Some(rope)
}

/// First character (char index, char) that `enc` cannot represent.
pub fn first_unencodable(rope: &Rope, enc: Encoding) -> Option<(usize, char)> {
    if enc != Encoding::Windows1252 {
        return None;
    }
    let mut idx = 0;
    for chunk in rope.chunks() {
        if chunk.is_ascii() {
            idx += chunk.len();
            continue;
        }
        for c in chunk.chars() {
            if cp1252_encode_char(c).is_none() {
                return Some((idx, c));
            }
            idx += 1;
        }
    }
    None
}

/// Writes `rope` encoded with `enc` (BOM included). Unencodable chars become '?'.
pub fn write_encoded<W: Write + ?Sized>(rope: &Rope, enc: Encoding, w: &mut W) -> io::Result<()> {
    w.write_all(enc.bom())?;
    let mut out: Vec<u8> = Vec::with_capacity(64 * 1024);
    for chunk in rope.chunks() {
        match enc {
            Encoding::Utf8 | Encoding::Utf8Bom => w.write_all(chunk.as_bytes())?,
            Encoding::Windows1252 => {
                out.clear();
                out.extend(chunk.chars().map(|c| cp1252_encode_char(c).unwrap_or(b'?')));
                w.write_all(&out)?;
            }
            _ => {
                out.clear();
                let be = enc.big_endian();
                for u in chunk.encode_utf16() {
                    out.extend_from_slice(&if be { u.to_be_bytes() } else { u.to_le_bytes() });
                }
                w.write_all(&out)?;
            }
        }
    }
    Ok(())
}

pub fn encode(rope: &Rope, enc: Encoding) -> Vec<u8> {
    let mut v = Vec::with_capacity(rope.len_bytes() + 4);
    write_encoded(rope, enc, &mut v).unwrap();
    v
}
