//! Decoding bytes into a rope: streaming, from files, and in parallel for large UTF-8.

use super::Encoding;

use super::cp1252::cp1252_decode_byte;
use super::detect::sniff;
use ropey::{Rope, RopeBuilder};
use std::io::{self, Read};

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
            match self.strip_bom(bytes, last) {
                Some(rest) => bytes = rest,
                None => return Ok(&self.buf),
            }
        }
        match self.enc {
            Encoding::Utf8 | Encoding::Utf8Bom => self.decode_utf8(bytes, last)?,
            Encoding::Windows1252 => {
                self.buf.reserve(bytes.len());
                self.buf.extend(bytes.iter().map(|&b| cp1252_decode_byte(b)));
            }
            _ => self.decode_utf16(bytes, last),
        }
        Ok(&self.buf)
    }

    /// The bytes after the encoding's byte order mark, if they start with it. None while the
    /// chunk is a prefix of the mark (kept until more bytes come).
    fn strip_bom<'b>(&mut self, bytes: &'b [u8], last: bool) -> Option<&'b [u8]> {
        let bom = self.enc.bom();
        if bytes.len() < bom.len() && !last && bom.starts_with(bytes) {
            self.pending = bytes.to_vec();
            return None;
        }
        self.skip_bom = false;
        Some(if !bom.is_empty() && bytes.starts_with(bom) { &bytes[bom.len()..] } else { bytes })
    }

    /// UTF-8; an incomplete sequence at the end of a chunk waits for the next one.
    fn decode_utf8(&mut self, bytes: &[u8], last: bool) -> Result<(), InvalidUtf8> {
        match std::str::from_utf8(bytes) {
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
        }
        Ok(())
    }

    /// UTF-16 (byte order from the encoding). Unpaired surrogates become U+FFFD; an odd byte
    /// at the end of a chunk waits for the next one.
    fn decode_utf16(&mut self, bytes: &[u8], last: bool) {
        let be = self.enc.big_endian();
        let even = bytes.len() & !1;
        self.buf.reserve(even / 2);
        for &pair in bytes[..even].as_chunks::<2>().0 {
            self.push_utf16_unit(if be { u16::from_be_bytes(pair) } else { u16::from_le_bytes(pair) });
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

    #[inline]
    fn push_utf16_unit(&mut self, u: u16) {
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
