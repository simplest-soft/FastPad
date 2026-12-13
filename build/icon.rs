// Lightpad icon, drawn in code (shared by build.rs and examples\gen_msix_assets.rs).
//
// A rounded blue square with white "text lines" and a small yellow spark.

/// Returns `size * size` RGBA pixels (straight alpha).
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];
    let radius = s * 0.2;
    let inset = s * 0.04;
    // Text lines: (y fraction, start x fraction, end x fraction)
    let lines: [(f32, f32, f32); 4] = [(0.30, 0.22, 0.70), (0.45, 0.22, 0.78), (0.60, 0.22, 0.58), (0.75, 0.22, 0.68)];
    let line_h = (s * 0.075).max(1.0);
    for py in 0..size {
        for px in 0..size {
            // 4x4 supersampling for smooth edges.
            let mut acc = [0f32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = px as f32 + (sx as f32 + 0.5) / 4.0;
                    let y = py as f32 + (sy as f32 + 0.5) / 4.0;
                    let c = sample(x, y, s, inset, radius, &lines, line_h);
                    for i in 0..4 {
                        acc[i] += c[i] / 16.0;
                    }
                }
            }
            let a = acc[3];
            let idx = ((py * size + px) * 4) as usize;
            if a > 0.0 {
                out[idx] = (acc[0] / a * 255.0).round().clamp(0.0, 255.0) as u8;
                out[idx + 1] = (acc[1] / a * 255.0).round().clamp(0.0, 255.0) as u8;
                out[idx + 2] = (acc[2] / a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            out[idx + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

fn sample(x: f32, y: f32, s: f32, inset: f32, r: f32, lines: &[(f32, f32, f32)], lh: f32) -> [f32; 4] {
    // Rounded rectangle test.
    let (l, t, rr, b) = (inset, inset, s - inset, s - inset);
    if x < l || x > rr || y < t || y > b {
        return [0.0; 4];
    }
    let cx = x.clamp(l + r, rr - r);
    let cy = y.clamp(t + r, b - r);
    if (x - cx).powi(2) + (y - cy).powi(2) > r * r {
        return [0.0; 4];
    }
    // Background gradient: #2B6CE0 (top) to #1A4FB0 (bottom), premultiplied with alpha 1.
    let g = (y - t) / (b - t);
    let mut col =
        [(0x2B as f32 * (1.0 - g) + 0x1A as f32 * g) / 255.0, (0x6C as f32 * (1.0 - g) + 0x4F as f32 * g) / 255.0, (0xE0 as f32 * (1.0 - g) + 0xB0 as f32 * g) / 255.0, 1.0];
    for &(fy, fx0, fx1) in lines {
        let yc = fy * s;
        if (y - yc).abs() <= lh / 2.0 && x >= fx0 * s && x <= fx1 * s {
            col = [1.0, 1.0, 1.0, 1.0];
        }
    }
    // Spark: a small yellow diamond in the lower right.
    let (dx, dy) = (x - s * 0.76, y - s * 0.70);
    if dx.abs() / (s * 0.09) + dy.abs() / (s * 0.15) <= 1.0 {
        col = [1.0, 0.82, 0.18, 1.0];
    }
    col
}

/// Encodes RGBA pixels as a PNG using stored (uncompressed) deflate blocks.
#[allow(dead_code)]
pub fn png_encode(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = Vec::with_capacity(data.len() + 4);
        body.extend_from_slice(kind);
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity(((width * 4 + 1) * height) as usize);
    for row in 0..height as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[row * width as usize * 4..(row + 1) * width as usize * 4]);
    }
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    if raw.is_empty() {
        z.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    while let Some(c) = chunks.next() {
        z.push(if chunks.peek().is_none() { 1 } else { 0 });
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}
