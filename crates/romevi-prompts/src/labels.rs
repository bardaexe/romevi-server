// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What each key cap reads, and the caps the framework's icon movie carries: one per key with a
//! label, and the mouse that moves the camera.

use crate::pad::vk;

/// A key cap of the framework's movie: a Windows virtual key (`0..=255`, the generic one for
/// Shift, Ctrl and Alt of either side), or one of the mouse look caps from [`LOOK`] on.
pub type Cap = u16;

/// The mouse moving the camera (`Mouse`), then up, down, left and right (`M↑` ...): what the
/// right stick's prompts show when no key moves the camera that way.
pub const LOOK: Cap = 256;
pub const LOOK_UP: Cap = 257;
pub const LOOK_DOWN: Cap = 258;
pub const LOOK_LEFT: Cap = 259;
pub const LOOK_RIGHT: Cap = 260;
/// One past the highest cap.
pub const CAPS: usize = 261;

/// The key a label names for `key`: Shift, Ctrl and Alt of either side read as the plain key.
#[must_use]
pub fn canonical(key: u8) -> u8 {
    match key {
        0xA0 | 0xA1 => vk::SHIFT,
        0xA2 | 0xA3 => vk::CONTROL,
        0xA4 | 0xA5 => vk::ALT,
        other => other,
    }
}

/// The character a US keyboard prints on each punctuation key: what [`label`] shows when the
/// player's layout gives none.
#[must_use]
pub fn us_printed(key: u8) -> Option<char> {
    Some(match key {
        0xBA => ';',
        0xBB => '=',
        0xBC => ',',
        0xBD => '-',
        0xBE => '.',
        0xBF => '/',
        0xC0 => '`',
        0xDB => '[',
        0xDC => '\\',
        0xDD => ']',
        0xDE => '\'',
        0xE2 => '\\',
        _ => return None,
    })
}

/// What the cap of `cap` reads; `None` for a key without a label, which keeps the pad's
/// picture. Punctuation reads as `printed` gives it (the player's keyboard layout), letters as
/// the key named.
#[must_use]
pub fn label(cap: Cap, printed: &dyn Fn(u8) -> Option<char>) -> Option<String> {
    let text = match cap {
        LOOK => "Mouse",
        LOOK_UP => "M\u{2191}",
        LOOK_DOWN => "M\u{2193}",
        LOOK_LEFT => "M\u{2190}",
        LOOK_RIGHT => "M\u{2192}",
        _ => {
            let key = u8::try_from(cap).ok()?;
            return key_label(canonical(key), printed);
        }
    };
    Some(text.to_owned())
}

fn key_label(key: u8, printed: &dyn Fn(u8) -> Option<char>) -> Option<String> {
    let text = match key {
        vk::LMB => "LMB",
        vk::RMB => "RMB",
        vk::MMB => "MMB",
        vk::MOUSE4 => "M4",
        vk::MOUSE5 => "M5",
        vk::BACK => "\u{232B}",
        vk::TAB => "Tab",
        vk::WHEEL_UP => "Wheel\u{2191}",
        vk::WHEEL_DOWN => "Wheel\u{2193}",
        vk::RETURN => "\u{21B5}",
        vk::SHIFT => "Shift",
        vk::CONTROL => "Ctrl",
        vk::ALT => "Alt",
        0x13 => "Pause",
        0x14 => "Caps",
        vk::ESCAPE => "Esc",
        vk::SPACE => "Space",
        0x21 => "PgUp",
        0x22 => "PgDn",
        0x23 => "End",
        0x24 => "Home",
        vk::LEFT => "\u{2190}",
        vk::UP => "\u{2191}",
        vk::RIGHT => "\u{2192}",
        vk::DOWN => "\u{2193}",
        0x2D => "Ins",
        0x2E => "Del",
        b'0'..=b'9' | b'A'..=b'Z' => return Some(char::from(key).to_string()),
        0x60..=0x69 => return Some(format!("Num{}", key - 0x60)),
        0x6A => "Num*",
        0x6B => "Num+",
        0x6D => "Num-",
        0x6E => "Num.",
        0x6F => "Num/",
        0x70..=0x87 => return Some(format!("F{}", key - 0x6F)),
        0x90 => "NumLk",
        0x91 => "ScrLk",
        0xBA..=0xC0 | 0xDB..=0xDE | 0xE2 => {
            let shown = printed(key)
                .or_else(|| us_printed(key))
                .filter(|c| !c.is_control() && !c.is_whitespace())?;
            return Some(shown.to_uppercase().collect());
        }
        _ => return None,
    };
    Some(text.to_owned())
}

/// Every cap that has a label, keys first: the caps the framework's movie carries.
#[must_use]
pub fn all_caps(printed: &dyn Fn(u8) -> Option<char>) -> Vec<(Cap, String)> {
    (0..CAPS as Cap)
        .filter(|&cap| cap >= LOOK || u8::try_from(cap).is_ok_and(|key| canonical(key) == key))
        .filter_map(|cap| Some((cap, label(cap, printed)?)))
        .collect()
}

/// The cap that shows `key`.
#[must_use]
pub fn cap_of(key: u8) -> Cap {
    Cap::from(canonical(key))
}

#[cfg(test)]
mod tests {
    use super::{LOOK, LOOK_UP, all_caps, cap_of, label, us_printed};

    #[test]
    fn keys_read_as_their_caps_and_both_sides_of_a_modifier_read_alike() {
        let us = &us_printed;
        let read = |key: u8| label(cap_of(key), us);
        assert_eq!(read(b'Q').as_deref(), Some("Q"));
        assert_eq!(read(b'5').as_deref(), Some("5"));
        assert_eq!(read(0x0D).as_deref(), Some("\u{21B5}"));
        assert_eq!(read(0x08).as_deref(), Some("\u{232B}"));
        assert_eq!(read(0xA0), read(0x10));
        assert_eq!(read(0xA3).as_deref(), Some("Ctrl"));
        assert_eq!(read(0x62).as_deref(), Some("Num2"));
        assert_eq!(read(0x7B).as_deref(), Some("F12"));
        assert_eq!(read(0x87).as_deref(), Some("F24"));
        assert_eq!(read(0x0E).as_deref(), Some("Wheel\u{2191}"));
        assert_eq!(read(0x01).as_deref(), Some("LMB"));
        assert_eq!(read(0xBA).as_deref(), Some(";"));
        assert_eq!(read(0xFF), None);
        assert_eq!(label(LOOK, us).as_deref(), Some("Mouse"));
        assert_eq!(label(LOOK_UP, us).as_deref(), Some("M\u{2191}"));
    }

    #[test]
    fn punctuation_reads_as_the_layout_prints_it() {
        // A layout that prints a lower-case letter on the US semicolon key.
        let layout = |key: u8| (key == 0xBA).then_some('\u{f6}');
        assert_eq!(label(cap_of(0xBA), &layout).as_deref(), Some("\u{d6}"));
        assert_eq!(label(cap_of(0xBC), &layout).as_deref(), Some(","));
    }

    #[test]
    fn the_movie_carries_one_cap_per_label() {
        let caps = all_caps(&us_printed);
        assert!(caps.len() > 100, "{}", caps.len());
        let mut labels: Vec<&str> = caps.iter().map(|(_, label)| label.as_str()).collect();
        let count = labels.len();
        labels.sort_unstable();
        labels.dedup();
        // The ISO key beside left Shift prints what the US backslash key does.
        assert_eq!(labels.len() + 1, count);
        assert!(!caps.iter().any(|&(cap, _)| cap == 0xA0));
    }
}
