// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Words for the player inside a frame: a refusal's or a kick's text, a held arrival's message.
//! Frames are ASCII lines, so the text travels escaped: every byte but a printable ASCII one
//! (and `%` itself) as `%` and two hex digits. Both ends also clean it: control characters
//! become spaces, and it is cut to its limit on a character's edge.

/// The longest text a refusal or a kick carries, in bytes.
pub const MAX_TEXT: usize = 256;

/// The escape byte.
const ESCAPE: u8 = b'%';

/// Hex digits, upper case.
const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// `text` with control characters as spaces, at most `max` bytes (cut on a character's edge).
pub fn shown(text: &str, max: usize) -> String {
    let mut kept = String::with_capacity(text.len().min(max));
    for character in text.chars() {
        let character = if character.is_control() {
            ' '
        } else {
            character
        };
        if kept.len() + character.len_utf8() > max {
            break;
        }
        kept.push(character);
    }
    kept
}

/// `text` as a frame carries it: printable ASCII and spaces as they are, every other byte (and
/// `%`) escaped.
pub fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for byte in text.bytes() {
        if (byte == b' ' || byte.is_ascii_graphic()) && byte != ESCAPE {
            escaped.push(char::from(byte));
        } else {
            escaped.push(char::from(ESCAPE));
            escaped.push(char::from(HEX[usize::from(byte >> 4)]));
            escaped.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    escaped
}

/// The text an escaped field carries; none when an escape is cut short, not hex, or the bytes
/// are not UTF-8.
pub fn unescape(field: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(field.len());
    let mut rest = field.bytes();
    while let Some(byte) = rest.next() {
        if byte == ESCAPE {
            let high = hex(rest.next()?)?;
            let low = hex(rest.next()?)?;
            bytes.push(high << 4 | low);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// One hex digit's value.
fn hex(digit: u8) -> Option<u8> {
    char::from(digit)
        .to_digit(16)
        .and_then(|value| u8::try_from(value).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_text_crosses_as_ascii_and_comes_back() {
        for text in [
            "Checking your account...",
            "100% sure",
            "Fila: posição 3 de 12",
            "",
        ] {
            let escaped = escape(text);
            assert!(escaped.is_ascii() && !escaped.contains('\n'), "{escaped}");
            assert_eq!(unescape(&escaped).as_deref(), Some(text));
        }
        assert_eq!(escape("a%b"), "a%25b");
        assert_eq!(escape("a\nb"), "a%0Ab");
        for bad in ["%", "%4", "%G0", "%FF"] {
            assert_eq!(unescape(bad), None, "{bad}");
        }
    }

    #[test]
    fn shown_text_has_no_control_characters_and_keeps_to_its_limit() {
        assert_eq!(shown("one\ttwo\r\nthree", 64), "one two  three");
        assert_eq!(shown("abcdef", 4), "abcd");
        // A character is never cut in half.
        assert_eq!(shown("aé", 2), "a");
        assert_eq!(shown(&"x".repeat(300), MAX_TEXT).len(), MAX_TEXT);
    }
}
