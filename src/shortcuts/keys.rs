//! Key chords: parsing and displaying "Ctrl+Shift+K", virtual-key names.

/// A key combination: modifiers plus a Windows virtual-key code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyChord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub vk: u16,
}

const NAMED_KEYS: &[(&str, u16)] = &[
    ("Backspace", 0x08),
    ("Tab", 0x09),
    ("Enter", 0x0D),
    ("Escape", 0x1B),
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("=", 0xBB),
    ("-", 0xBD),
    (",", 0xBC),
    (".", 0xBE),
    ("/", 0xBF),
    (";", 0xBA),
    ("`", 0xC0),
    ("[", 0xDB),
    ("\\", 0xDC),
    ("]", 0xDD),
    ("'", 0xDE),
    ("Pause", 0x13),
    ("NumMultiply", 0x6A),
    ("NumAdd", 0x6B),
    ("NumSubtract", 0x6D),
    ("NumDecimal", 0x6E),
    ("NumDivide", 0x6F),
];

const ALIASES: &[(&str, u16)] =
    &[("esc", 0x1B), ("return", 0x0D), ("del", 0x2E), ("ins", 0x2D), ("pgup", 0x21), ("pgdn", 0x22), ("plus", 0xBB), ("minus", 0xBD), ("comma", 0xBC), ("period", 0xBE)];

pub fn vk_name(vk: u16) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => NAMED_KEYS.iter().find(|(_, v)| *v == vk).map(|(n, _)| n.to_string()).unwrap_or_else(|| format!("VK{vk:02X}")),
    }
}

fn parse_key(name: &str) -> Option<u16> {
    let n = name.trim();
    if n.len() == 1 {
        let c = n.chars().next()?.to_ascii_uppercase();
        if c.is_ascii_alphanumeric() {
            return Some(c as u16);
        }
        if c == '+' {
            return Some(0xBB);
        }
    }
    if let Some(num) = n.strip_prefix(['F', 'f'])
        && let Ok(k) = num.parse::<u16>()
        && (1..=24).contains(&k)
    {
        return Some(0x6F + k);
    }
    if let Some(num) = n.strip_prefix("Num")
        && let Ok(k) = num.parse::<u16>()
        && k <= 9
    {
        return Some(0x60 + k);
    }
    let lower = n.to_ascii_lowercase();
    NAMED_KEYS.iter().find(|(k, _)| k.to_ascii_lowercase() == lower).or_else(|| ALIASES.iter().find(|(k, _)| *k == lower)).map(|(_, v)| *v)
}

impl KeyChord {
    pub fn new(ctrl: bool, shift: bool, alt: bool, vk: u16) -> Self {
        KeyChord { ctrl, shift, alt, vk }
    }

    /// Parses "Ctrl+Shift+T", "Alt+F4", "Ctrl+=", "Ctrl++".
    pub fn parse(s: &str) -> Option<KeyChord> {
        let s = s.trim();
        if s.is_empty() {
            return None;
        }
        let (mods, key) = if let Some(stripped) = s.strip_suffix("++") {
            (stripped, "+")
        } else {
            match s.rfind('+') {
                Some(i) => (&s[..i], &s[i + 1..]),
                None => ("", s),
            }
        };
        let mut c = KeyChord::new(false, false, false, parse_key(key)?);
        for m in mods.split('+').map(str::trim).filter(|m| !m.is_empty()) {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => c.ctrl = true,
                "shift" => c.shift = true,
                "alt" => c.alt = true,
                _ => return None,
            }
        }
        Some(c)
    }

    pub fn display(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        s.push_str(&vk_name(self.vk));
        s
    }
}
