//! Encoding a rope for saving.

use super::Encoding;

use super::cp1252::cp1252_encode_char;
use ropey::Rope;
use std::io::{self, Write};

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
