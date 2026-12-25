// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the game's keys mean to a page: the rules of the host's keyboard that need no engine.

use std::collections::BTreeMap;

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

/// How many key presses went to the page that has the keyboard, for the log: counts only, never
/// which keys. The holder of the frames ([`crate::web::ROOT`]) decides who has it by the same
/// rule: the page given it last, and once that gives it back the one before.
#[derive(Default)]
pub struct Presses {
    /// The pages given the keyboard that have not given it back, the last first to have it.
    holders: Vec<String>,
    /// Presses handed to the engine for each page since it was last given the keyboard.
    handed: BTreeMap<String, u64>,
}

impl Presses {
    /// `page` was given the keyboard, or gave it back (or went).
    pub fn focus(&mut self, page: &str, given: bool) {
        self.holders.retain(|holder| holder != page);
        if given {
            self.holders.push(page.to_owned());
            self.handed.insert(page.to_owned(), 0);
        }
    }

    /// A key was pressed.
    pub fn pressed(&mut self) {
        if let Some(count) = self
            .holders
            .last()
            .and_then(|page| self.handed.get_mut(page))
        {
            *count += 1;
        }
    }

    /// A line for the log from one of the frames' holder (`<page> <presses> <in a text field>`, `?`
    /// for a page that did not answer); none for a page that got no key.
    pub fn said(&mut self, line: &str) -> Option<String> {
        let mut words = line.split(' ');
        let (page, came, field) = (words.next()?, words.next()?, words.next()?);
        let handed = if self.holders.iter().any(|holder| holder == page) {
            self.handed.insert(page.to_owned(), 0)
        } else {
            self.handed.remove(page)
        }
        .filter(|handed| *handed > 0)?;
        let what = match came {
            "?" => "it does not say how many reached it".to_owned(),
            "0" => "none of them reached it".to_owned(),
            _ => format!("{came} reached it, {field} of them in a text field"),
        };
        Some(format!(
            "{page} had the keyboard: {handed} key presses sent to it, {what}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_presses_of_the_page_that_has_the_keyboard_are_counted_and_said_once() {
        let mut presses = Presses::default();
        presses.pressed();
        presses.focus("chat", true);
        presses.pressed();
        presses.pressed();
        // A menu opens over it, and closes: the chat has the keyboard again.
        presses.focus("menu", true);
        presses.pressed();
        presses.focus("menu", false);
        presses.pressed();
        presses.focus("chat", false);
        presses.pressed();
        let said = presses.said("menu 1 0").unwrap();
        assert!(said.starts_with("menu had the keyboard: 1 key presses sent to it, 1 reached it"));
        let said = presses.said("chat 0 0").unwrap();
        assert!(
            said.contains("3 key presses sent to it, none of them reached it"),
            "{said}"
        );
        assert_eq!(presses.said("chat 0 0"), None, "said once");
        presses.focus("chat", true);
        assert_eq!(presses.said("chat 0 0"), None, "no key, nothing to say");
        presses.pressed();
        presses.focus("chat", false);
        assert!(presses.said("chat ? ?").unwrap().contains("does not say"));
        assert_eq!(presses.said(""), None);
    }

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
