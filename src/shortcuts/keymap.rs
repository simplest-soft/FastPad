//! The active key bindings, and assigning or resetting a command's shortcut.

use super::Command;

use super::keys::KeyChord;
use std::collections::BTreeMap;

/// Active key bindings.
#[derive(Clone, Debug)]
pub struct Keymap {
    bindings: BTreeMap<KeyChord, Command>,
    by_command: BTreeMap<Command, KeyChord>,
}

impl Keymap {
    /// Builds the keymap from defaults plus `overrides` (command id -> chord; "" unbinds).
    /// Returns the keymap and human-readable errors (unknown ids, bad chords, conflicts).
    pub fn build(overrides: &BTreeMap<String, String>) -> (Keymap, Vec<String>) {
        let mut errors = Vec::new();
        let mut assigned: BTreeMap<Command, Option<KeyChord>> = BTreeMap::new();
        for &c in Command::ALL {
            assigned.insert(c, KeyChord::parse(c.default_keys()));
        }
        for (id, keys) in overrides {
            let Some(cmd) = Command::from_id(id) else {
                errors.push(format!("shortcuts: unknown command \"{id}\""));
                continue;
            };
            if keys.trim().is_empty() {
                assigned.insert(cmd, None);
                continue;
            }
            match KeyChord::parse(keys) {
                Some(k) => {
                    // An override takes the chord from any default binding.
                    for (other, ok) in assigned.iter_mut() {
                        if *other != cmd && *ok == Some(k) && !overrides.contains_key(other.id()) {
                            *ok = None;
                        }
                    }
                    assigned.insert(cmd, Some(k));
                }
                None => errors.push(format!("shortcuts: \"{id}\": cannot parse \"{keys}\"")),
            }
        }
        let mut bindings = BTreeMap::new();
        let mut by_command = BTreeMap::new();
        for (cmd, k) in assigned {
            let Some(k) = k else { continue };
            if let Some(prev) = bindings.get(&k) {
                errors.push(format!("shortcuts: {} is assigned to both \"{}\" and \"{}\"", k.display(), Command::id(*prev), cmd.id()));
                continue;
            }
            bindings.insert(k, cmd);
            by_command.insert(cmd, k);
        }
        (Keymap { bindings, by_command }, errors)
    }

    pub fn lookup(&self, k: KeyChord) -> Option<Command> {
        self.bindings.get(&k).copied()
    }

    pub fn chord_for(&self, c: Command) -> Option<KeyChord> {
        self.by_command.get(&c).copied()
    }

    pub fn display_for(&self, c: Command) -> String {
        self.chord_for(c).map(|k| k.display()).unwrap_or_default()
    }

    /// Whether `c`'s shortcut differs from its default.
    pub fn is_changed(&self, c: Command) -> bool {
        self.chord_for(c) != KeyChord::parse(c.default_keys())
    }

    /// (command, shortcut) for every command, in declaration order.
    pub fn table(&self) -> Vec<(Command, String)> {
        Command::ALL.iter().map(|&c| (c, self.display_for(c))).collect()
    }
}

/// Why `k` cannot be a shortcut, if it cannot: shortcuts need Ctrl or Alt (plain and Shift
/// keys type text and move the caret), except the function keys; and the key must have a name
/// that settings.json can hold.
pub fn unusable_reason(k: KeyChord) -> Option<&'static str> {
    let f_key = (0x70..=0x87).contains(&k.vk);
    if !(k.ctrl || k.alt || f_key) {
        return Some("A shortcut needs Ctrl or Alt, or a function key (F1 to F24).");
    }
    if KeyChord::parse(&k.display()) != Some(k) {
        return Some("This key cannot be used in a shortcut.");
    }
    None
}

/// Overrides after giving `cmd` the shortcut `chord` (`None` removes its shortcut). A command
/// that held the chord loses it; it is returned so the change can be reported. Overrides equal
/// to the default are dropped, so settings.json lists only real changes.
pub fn assign(overrides: &BTreeMap<String, String>, cmd: Command, chord: Option<KeyChord>) -> (BTreeMap<String, String>, Option<Command>) {
    let (km, _) = Keymap::build(overrides);
    let mut out = overrides.clone();
    let taken = chord.and_then(|k| km.lookup(k)).filter(|&o| o != cmd);
    if let Some(o) = taken {
        set_override(&mut out, o, None);
    }
    set_override(&mut out, cmd, chord);
    (out, taken)
}

/// Overrides after putting `cmd` back to its default shortcut (taking it from any command that
/// was given that chord).
pub fn reset(overrides: &BTreeMap<String, String>, cmd: Command) -> (BTreeMap<String, String>, Option<Command>) {
    assign(overrides, cmd, KeyChord::parse(cmd.default_keys()))
}

fn set_override(out: &mut BTreeMap<String, String>, cmd: Command, chord: Option<KeyChord>) {
    if chord == KeyChord::parse(cmd.default_keys()) {
        out.remove(cmd.id());
    } else {
        out.insert(cmd.id().to_string(), chord.map(|k| k.display()).unwrap_or_default());
    }
}
