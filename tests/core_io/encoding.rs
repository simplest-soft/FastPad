//! Encodings: BOM sniffing, round trips, chunk boundaries, Windows-1252 and line endings.

use super::*;

#[test]
fn sniff_boms_and_utf16() {
    assert_eq!(sniff(b"\xEF\xBB\xBFabc"), Encoding::Utf8Bom);
    assert_eq!(sniff(b"\xFF\xFEa\0"), Encoding::Utf16LeBom);
    assert_eq!(sniff(b"\xFE\xFF\0a"), Encoding::Utf16BeBom);
    assert_eq!(sniff(b"h\0e\0l\0l\0o\0"), Encoding::Utf16Le);
    assert_eq!(sniff(b"\0h\0e\0l\0l\0o"), Encoding::Utf16Be);
    assert_eq!(sniff(b"hello"), Encoding::Utf8);
    assert_eq!(sniff(b""), Encoding::Utf8);
}

#[test]
fn round_trip_every_encoding() {
    let text = "héllo €\r\nwörld\n\rlast";
    for enc in ALL_ENCODINGS {
        let rope = Rope::from_str(text);
        let bytes = encode(&rope, enc);
        let back = decode(&bytes, enc).unwrap();
        assert_eq!(back.to_string(), text, "{enc:?}");
        if enc != Encoding::Utf16Le && enc != Encoding::Utf16Be && enc != Encoding::Windows1252 && enc != Encoding::Utf8 {
            assert_eq!(decode_auto(&bytes).encoding, enc);
        }
    }
}

#[test]
fn surrogates_across_chunks() {
    let text = "a😀b".to_string();
    let bytes = encode(&Rope::from_str(&text), Encoding::Utf16LeBom);
    let mut d = Decoder::new(Encoding::Utf16LeBom);
    let mut out = String::new();
    for (i, b) in bytes.iter().enumerate() {
        out.push_str(d.push(&[*b], i == bytes.len() - 1).unwrap());
    }
    assert_eq!(out, text);
    // Lone surrogate and odd trailing byte become U+FFFD.
    let r = decode(&[0x00, 0xD8, 0x41, 0x00, 0x42], Encoding::Utf16Le).unwrap();
    assert_eq!(r.to_string(), "\u{FFFD}A\u{FFFD}");
}

#[test]
fn utf8_split_across_chunks_and_invalid() {
    let s = "€uro";
    let b = s.as_bytes();
    let mut d = Decoder::new(Encoding::Utf8);
    let mut out = String::new();
    out.push_str(d.push(&b[..1], false).unwrap());
    out.push_str(d.push(&b[1..], true).unwrap());
    assert_eq!(out, s);
    assert!(decode(b"ab\xFFc", Encoding::Utf8).is_err());
    let auto = decode_auto(b"caf\xE9 \x80");
    assert_eq!(auto.encoding, Encoding::Windows1252);
    assert_eq!(auto.rope.to_string(), "café €");
}

#[test]
fn cp1252_is_lossless_for_all_bytes() {
    let bytes: Vec<u8> = (0..=255u8).collect();
    let r = decode(&bytes, Encoding::Windows1252).unwrap();
    assert_eq!(encode(&r, Encoding::Windows1252), bytes);
    assert_eq!(first_unencodable(&r, Encoding::Windows1252), None);
    let r = Rope::from_str("ab€c日d");
    assert_eq!(first_unencodable(&r, Encoding::Windows1252), Some((4, '日')));
    assert_eq!(first_unencodable(&r, Encoding::Utf8), None);
    assert_eq!(encode(&r, Encoding::Windows1252), b"ab\x80c?d");
}

#[test]
fn line_ending_detection_and_names() {
    assert_eq!(detect_line_ending(&Rope::from_str("a\r\nb\r\nc\n")), Some(LineEnding::CrLf));
    assert_eq!(detect_line_ending(&Rope::from_str("a\nb\n")), Some(LineEnding::Lf));
    assert_eq!(detect_line_ending(&Rope::from_str("a\rb\r")), Some(LineEnding::Cr));
    assert_eq!(detect_line_ending(&Rope::from_str("ab")), None);
    assert_eq!(LineEnding::parse("LF"), Some(LineEnding::Lf));
    assert_eq!(LineEnding::parse("crlf").unwrap().as_str(), "\r\n");
    assert_eq!(LineEnding::parse("x"), None);
    assert_eq!(Encoding::parse("utf-8"), Some(Encoding::Utf8));
    assert_eq!(Encoding::parse("UTF-8 BOM"), Some(Encoding::Utf8Bom));
    assert_eq!(Encoding::parse("ansi"), Some(Encoding::Windows1252));
    assert_eq!(Encoding::parse("nope"), None);
    for e in ALL_ENCODINGS {
        assert_eq!(Encoding::parse(e.name()), Some(e));
    }
}

#[test]
fn read_file_large_and_fallback() {
    let dir = TempDir::new("enc");
    let p = dir.join("big.txt");
    let line = "Ünïcödé line with text\r\n";
    // Over 8 MB: the rope is built on several threads.
    let text = line.repeat(400_000);
    std::fs::write(&p, &text).unwrap();
    let d = read_file(&p, None).unwrap();
    assert_eq!(d.encoding, Encoding::Utf8);
    assert_eq!(d.rope.len_bytes(), text.len());
    // Invalid byte far beyond the first chunk falls back to 1252.
    let mut bytes = text.clone().into_bytes();
    bytes.push(0xFF);
    std::fs::write(&p, &bytes).unwrap();
    let d = read_file(&p, None).unwrap();
    assert_eq!(d.encoding, Encoding::Windows1252);
    assert_eq!(encode(&d.rope, Encoding::Windows1252).len(), bytes.len());
    let d = read_file(&p, Some(Encoding::Windows1252)).unwrap();
    assert_eq!(d.encoding, Encoding::Windows1252);
    // Forcing UTF-8 on invalid bytes is an error, not a silent fallback.
    assert!(read_file(&p, Some(Encoding::Utf8)).is_err_and(|e| e.kind() == std::io::ErrorKind::InvalidData));
    // One huge line: no place to cut, so it is decoded in one piece.
    let long = "x".repeat(9 << 20);
    std::fs::write(&p, &long).unwrap();
    assert_eq!(read_file(&p, None).unwrap().rope.len_bytes(), long.len());
}
