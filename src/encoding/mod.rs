//! Text encodings: detection, streaming decode into a rope, and encoding for saving.
//!
//! Supported: UTF-8 (with or without BOM), UTF-16 LE/BE (with or without BOM, sniffed) and a
//! Windows-1252 fallback that maps every byte to a char, so any file round-trips losslessly.
//! Line endings are kept exactly as they are in the rope.

mod cp1252;
mod decode;
mod detect;
mod encode;

pub use cp1252::{cp1252_decode_byte, cp1252_encode_char};
pub use decode::{Decoded, Decoder, InvalidUtf8, decode, decode_auto, decode_reader, read_file, rope_from_utf8_parallel};
pub use detect::{detect_line_ending, sniff};
pub use encode::{encode, first_unencodable, write_encoded};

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
