// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game's keys mean to a page: the rules of the host's keyboard that need no engine.

/// The virtual keys of the letters: A to Z, in the alphabet's order, each its own capital.
pub const LETTER_A: u32 = 0x41;
pub const LETTER_Z: u32 = 0x5a;

/// The letter Control is held with, as a page names the key; none for another key. Windows says
/// no text for it, and without a name copy, paste and select all do nothing. It is the key's own
/// letter, whatever the keyboard's layout types there.
pub fn shortcut_letter(virtual_key: u32, control: bool) -> Option<char> {
    if !control || !(LETTER_A..=LETTER_Z).contains(&virtual_key) {
        return None;
    }
    char::from_u32(virtual_key).map(|letter| letter.to_ascii_lowercase())
}

/// Whether a key pressed with Control and Alt held types text: AltGr is both to Windows. The
/// engine takes no text from a key with a modifier held, so such a key goes to it without them.
pub fn typed_with_alt_graph(control: bool, alt: bool, text: Option<&str>) -> bool {
    control && alt && text.is_some_and(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_with_a_letter_is_named_after_the_letter() {
        for (virtual_key, letter) in [
            (LETTER_A, 'a'),
            (u32::from(b'C'), 'c'),
            (u32::from(b'V'), 'v'),
            (u32::from(b'X'), 'x'),
            (LETTER_Z, 'z'),
        ] {
            assert_eq!(shortcut_letter(virtual_key, true), Some(letter));
            assert_eq!(shortcut_letter(virtual_key, false), None, "without Control");
        }
        // The keys just before and after the letters, a digit and a function key.
        for other in [LETTER_A - 1, LETTER_Z + 1, u32::from(b'1'), 0x70] {
            assert_eq!(shortcut_letter(other, true), None, "{other:#x}");
        }
    }

    #[test]
    fn alt_graph_types_and_a_shortcut_with_both_keys_does_not() {
        // "@" with AltGr and Q on a German keyboard, the euro sign with AltGr and E.
        assert!(typed_with_alt_graph(true, true, Some("@")));
        assert!(typed_with_alt_graph(true, true, Some("\u{20ac}")));
        // Control and Alt with a key that types nothing is a shortcut: both stay held.
        assert!(!typed_with_alt_graph(true, true, None));
        assert!(!typed_with_alt_graph(true, true, Some("")));
        assert!(!typed_with_alt_graph(true, false, Some("a")));
        assert!(!typed_with_alt_graph(false, true, Some("a")));
    }
}
