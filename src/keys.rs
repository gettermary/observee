//! Key names for `press_key`: "mod+t", "cmd+shift+t", "enter", "f5", "mod+a delete".

use crate::util::{Result, fail};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// ⌘ on macOS; the Windows or Super key elsewhere.
    pub command: bool,
    pub control: bool,
    /// ⌥ on macOS; Alt elsewhere.
    pub option: bool,
    pub shift: bool,
    pub function: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combo {
    /// One of `KEYS`.
    pub key: &'static str,
    pub modifiers: Modifiers,
}

/// Every key observee can press, by its canonical name. Backends map these to their key codes.
pub const KEYS: &[&str] = &[
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    "0",
    "1",
    "2",
    "3",
    "4",
    "5",
    "6",
    "7",
    "8",
    "9",
    "=",
    "-",
    "[",
    "]",
    "'",
    ";",
    "\\",
    ",",
    "/",
    ".",
    "`",
    "return",
    "tab",
    "space",
    "delete",
    "forwarddelete",
    "escape",
    "home",
    "end",
    "pageup",
    "pagedown",
    "left",
    "right",
    "up",
    "down",
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
];

const ALIASES: &[(&str, &str)] = &[
    ("enter", "return"),
    ("backspace", "delete"),
    ("esc", "escape"),
    ("pgup", "pageup"),
    ("pgdn", "pagedown"),
    ("arrowleft", "left"),
    ("arrowright", "right"),
    ("arrowup", "up"),
    ("arrowdown", "down"),
    ("equal", "="),
    ("minus", "-"),
    ("leftbracket", "["),
    ("rightbracket", "]"),
    ("quote", "'"),
    ("semicolon", ";"),
    ("backslash", "\\"),
    ("comma", ","),
    ("slash", "/"),
    ("period", "."),
    ("grave", "`"),
];

pub fn canonical(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    let name = ALIASES.iter().find(|(alias, _)| *alias == name).map(|(_, key)| *key).unwrap_or(&name);
    KEYS.iter().copied().find(|key| *key == name)
}

/// Parses space-separated presses. `mod` means ⌘ when `primary_is_command`, otherwise Ctrl.
pub fn parse(keys: &str, primary_is_command: bool) -> Result<Vec<Combo>> {
    let combos: Vec<&str> = keys.split_whitespace().collect();
    if combos.is_empty() {
        return fail("No keys given. Example: \"mod+t\" or \"enter\".");
    }
    combos.into_iter().map(|combo| parse_combo(combo, primary_is_command)).collect()
}

fn parse_combo(combo: &str, primary_is_command: bool) -> Result<Combo> {
    let mut modifiers = Modifiers::default();
    let mut key = None;
    let mut parts: Vec<String> = combo.split('+').filter(|part| !part.is_empty()).map(str::to_lowercase).collect();
    // "cmd++" is the plus key itself, which is shift and "=".
    if combo.ends_with("++") || combo == "+" {
        parts.push("=".into());
        modifiers.shift = true;
    }
    for part in parts {
        match part.as_str() {
            "mod" | "primary" => {
                if primary_is_command {
                    modifiers.command = true
                } else {
                    modifiers.control = true
                }
            }
            "cmd" | "command" | "meta" | "super" | "win" | "windows" | "⌘" => modifiers.command = true,
            "ctrl" | "control" | "⌃" => modifiers.control = true,
            "alt" | "option" | "opt" | "⌥" => modifiers.option = true,
            "shift" | "⇧" => modifiers.shift = true,
            "fn" => modifiers.function = true,
            other => match canonical(other) {
                Some(_) if key.is_some() => {
                    return fail(format!(
                        "\"{combo}\" has two keys. Use spaces between separate presses, e.g. \"mod+a delete\"."
                    ));
                }
                Some(found) => key = Some(found),
                None => {
                    return fail(format!(
                        "Unknown key \"{other}\" in \"{combo}\". Use names like a, 1, enter, esc, tab, space, \
                         delete, up, f5, and modifiers mod, cmd, ctrl, alt, shift."
                    ));
                }
            },
        }
    }
    match key {
        Some(key) => Ok(Combo { key, modifiers }),
        None => fail(format!("\"{combo}\" has modifiers but no key.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        let combos = parse("cmd+shift+t", true).unwrap();
        assert_eq!(
            combos,
            vec![Combo { key: "t", modifiers: Modifiers { command: true, shift: true, ..Default::default() } }]
        );
    }

    #[test]
    fn mod_is_the_platform_shortcut_key() {
        assert!(parse("mod+c", true).unwrap()[0].modifiers.command);
        assert!(parse("mod+c", false).unwrap()[0].modifiers.control);
    }

    #[test]
    fn parses_sequences_and_aliases() {
        let keys: Vec<_> = parse("mod+a Backspace Enter esc", true).unwrap().into_iter().map(|c| c.key).collect();
        assert_eq!(keys, vec!["a", "delete", "return", "escape"]);
    }

    #[test]
    fn plus_key_is_shift_equals() {
        let combo = &parse("cmd++", true).unwrap()[0];
        assert_eq!(combo.key, "=");
        assert!(combo.modifiers.shift && combo.modifiers.command);
        assert!(!parse("cmd+=", true).unwrap()[0].modifiers.shift);
    }

    #[test]
    fn rejects_unknown_keys_and_bare_modifiers() {
        assert!(parse("cmd+banana", true).is_err());
        assert!(parse("cmd+shift", true).is_err());
        assert!(parse("a+b", true).is_err());
        assert!(parse("  ", true).is_err());
    }
}
