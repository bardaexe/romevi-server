// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Keys in a player's game, as in-game functions read them: names (`E`, `F5`, `LSHIFT`,
//! `MOUSE_LEFT`) for Windows virtual keys.

pub use romevi_session::packet::Keys;

/// Windows' virtual key of F1; F2 to F24 follow it.
const VK_F1: u32 = 0x70;
/// The last function key there is: F24.
const LAST_FUNCTION_KEY: u32 = 24;
/// Windows' virtual key of the number pad's 0; 1 to 9 follow it.
const VK_NUMPAD0: u32 = 0x60;
/// The last number pad digit.
const LAST_NUMPAD_DIGIT: u32 = 9;
/// Virtual keys are below this.
const KEY_CODES: u32 = 256;

const NAMED: [(&str, u32); 52] = [
    ("MOUSE_LEFT", 0x01),
    ("MOUSE_RIGHT", 0x02),
    ("MOUSE_MIDDLE", 0x04),
    ("MOUSE_EXTRABTN1", 0x05),
    ("MOUSE_EXTRABTN2", 0x06),
    ("BACK", 0x08),
    ("BACKSPACE", 0x08),
    ("TAB", 0x09),
    ("RETURN", 0x0D),
    ("ENTER", 0x0D),
    ("SHIFT", 0x10),
    ("CONTROL", 0x11),
    ("MENU", 0x12),
    ("PAUSE", 0x13),
    ("CAPITAL", 0x14),
    ("ESCAPE", 0x1B),
    ("SPACE", 0x20),
    ("PAGEUP", 0x21),
    ("PRIOR", 0x21),
    ("PAGEDOWN", 0x22),
    ("NEXT", 0x22),
    ("END", 0x23),
    ("HOME", 0x24),
    ("LEFT", 0x25),
    ("UP", 0x26),
    ("RIGHT", 0x27),
    ("DOWN", 0x28),
    ("INSERT", 0x2D),
    ("DELETE", 0x2E),
    ("MULTIPLY", 0x6A),
    ("ADD", 0x6B),
    ("SUBTRACT", 0x6D),
    ("DECIMAL", 0x6E),
    ("DIVIDE", 0x6F),
    ("NUMLOCK", 0x90),
    ("SCROLL", 0x91),
    ("LSHIFT", 0xA0),
    ("RSHIFT", 0xA1),
    ("LCONTROL", 0xA2),
    ("RCONTROL", 0xA3),
    ("LMENU", 0xA4),
    ("RMENU", 0xA5),
    ("SEMICOLON", 0xBA),
    ("PLUS", 0xBB),
    ("EQUALS", 0xBB),
    ("COMMA", 0xBC),
    ("MINUS", 0xBD),
    ("PERIOD", 0xBE),
    ("SLASH", 0xBF),
    ("GRAVE", 0xC0),
    ("LBRACKET", 0xDB),
    ("RBRACKET", 0xDD),
];

/// The virtual key `name` stands for: a letter, a digit, `F1`–`F24`, `NUMPAD0`–`NUMPAD9`, a
/// name of [`NAMED`] (any case), or the key's number itself.
pub fn code(name: &str) -> Option<u32> {
    let upper = name.trim().to_ascii_uppercase();
    let upper = upper.strip_prefix("IOM_").unwrap_or(&upper);
    if let [byte] = upper.as_bytes()
        && byte.is_ascii_alphanumeric()
    {
        return Some(u32::from(*byte));
    }
    if let Some(number) = upper.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())
        && (1..=LAST_FUNCTION_KEY).contains(&number)
    {
        return Some(VK_F1 + number - 1);
    }
    if let Some(number) = upper
        .strip_prefix("NUMPAD")
        .and_then(|n| n.parse::<u32>().ok())
        && number <= LAST_NUMPAD_DIGIT
    {
        return Some(VK_NUMPAD0 + number);
    }
    NAMED
        .iter()
        .find(|(known, _)| *known == upper)
        .map(|(_, code)| *code)
}

/// A key as a script names it: a name, or a virtual key's number.
pub(crate) fn from_lua(value: &mlua::Value) -> mlua::Result<u32> {
    let code = match value {
        mlua::Value::Integer(number) => u32::try_from(*number).ok().filter(|n| *n < KEY_CODES),
        mlua::Value::String(name) => code(&name.to_string_lossy()),
        _ => None,
    };
    code.ok_or_else(|| {
        mlua::Error::runtime(format!(
            "`{}` is not a key: a letter, a digit, F1 to F24, a name like LSHIFT, RETURN or \
             MOUSE_LEFT, or a virtual key's number",
            match value {
                mlua::Value::String(name) => name.to_string_lossy(),
                other => format!("{other:?}"),
            }
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_windows_virtual_keys() {
        for (name, expected) in [
            ("E", 0x45),
            ("e", 0x45),
            ("7", 0x37),
            ("F5", 0x74),
            ("f12", 0x7B),
            ("LSHIFT", 0xA0),
            ("MOUSE_LEFT", 1),
            ("NUMPAD4", 0x64),
            ("return", 0x0D),
        ] {
            assert_eq!(code(name), Some(expected), "{name}");
        }
        for name in ["", "F0", "F25", "NUMPAD10", "NOPE", "EE"] {
            assert_eq!(code(name), None, "{name}");
        }
    }
}
