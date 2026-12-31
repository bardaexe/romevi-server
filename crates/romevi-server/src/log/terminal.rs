// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A message made safe for a terminal: nothing in it moves the cursor, clears the screen, sets the
//! window's title or rings the bell. Colour codes may stay (a resource's coloured print in a
//! terminal), go, or be written out like every other control character, which shows as text
//! such as `\x1b` or `\u{9b}`.
use std::{borrow::Cow, fmt::Write};

/// What becomes of the colour codes in a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Colours {
    /// They stay, and the message ends with one reset when any did.
    Shown,
    /// They are left out.
    Removed,
    /// They are written out like any other control character.
    WrittenOut,
}

/// The longest colour code taken as one, in bytes from its escape to its `m`. A longer one is
/// written out: no colour needs more.
pub(crate) const MAX_COLOUR_CODE: usize = 32;

/// The escape character that starts a code.
const ESCAPE: char = '\x1b';
/// What follows the escape in a colour code (and in every other code that moves things).
const CODE_START: u8 = b'[';
/// What ends a colour code.
const COLOUR_END: u8 = b'm';
/// What puts the colours back as they were.
const RESET: &str = "\x1b[0m";

/// `message` as it may go to a terminal, borrowed when nothing in it had to change.
pub(crate) fn safe(message: &str, colours: Colours) -> Cow<'_, str> {
    if !message.chars().any(changes) {
        return Cow::Borrowed(message);
    }
    let mut safe = String::with_capacity(message.len());
    let mut coloured = false;
    let mut rest = message;
    while let Some(next) = rest.chars().next() {
        let taken = match colour_code(rest) {
            Code::Whole(length) if colours != Colours::WrittenOut => {
                if colours == Colours::Shown {
                    safe.push_str(&rest[..length]);
                    coloured = true;
                }
                length
            }
            Code::CutOff if colours != Colours::WrittenOut => rest.len(),
            _ => {
                put(&mut safe, next);
                next.len_utf8()
            }
        };
        rest = &rest[taken..];
    }
    if coloured {
        safe.push_str(RESET);
    }
    Cow::Owned(safe)
}

/// Whether `character` is a control character that does not pass as it is.
fn changes(character: char) -> bool {
    character.is_control() && !matches!(character, '\n' | '\t')
}

/// Adds `character` to `safe`: as it is, left out (a carriage return), or written out (`\x07`
/// for the C0 controls and DEL, `\u{9b}` for the C1 controls, which a terminal may take like an
/// escape).
fn put(safe: &mut String, character: char) {
    match character {
        '\r' => {}
        _ if !changes(character) => safe.push(character),
        _ if character.is_ascii() => {
            let _ = write!(safe, "\\x{:02x}", u32::from(character));
        }
        _ => {
            let _ = write!(safe, "\\u{{{:x}}}", u32::from(character));
        }
    }
}

/// What starts a piece of text.
enum Code {
    /// A colour code of that many bytes.
    Whole(usize),
    /// A colour code the text ends in the middle of.
    CutOff,
    /// Anything else.
    Not,
}

/// Whether `text` starts with a colour code: an escape, `[`, digits and `;`, then `m`.
fn colour_code(text: &str) -> Code {
    let bytes = text.as_bytes();
    if !text.starts_with(ESCAPE) || bytes.get(1).is_some_and(|byte| *byte != CODE_START) {
        return Code::Not;
    }
    let longest = bytes.len().min(MAX_COLOUR_CODE);
    for (index, byte) in bytes.iter().enumerate().take(longest).skip(1) {
        match *byte {
            CODE_START if index == 1 => {}
            COLOUR_END if index > 1 => return Code::Whole(index + 1),
            b'0'..=b'9' | b';' if index > 1 => {}
            _ => return Code::Not,
        }
    }
    if bytes.len() < MAX_COLOUR_CODE {
        Code::CutOff
    } else {
        Code::Not
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Colours; 3] = [Colours::Shown, Colours::Removed, Colours::WrittenOut];

    fn owned(message: &str, colours: Colours) -> String {
        safe(message, colours).into_owned()
    }

    #[test]
    fn a_colour_stays_with_one_reset_or_goes() {
        let red = "\x1b[31mred\x1b[0m and \x1b[1;38;5;203mbold\x1b[0m";
        assert_eq!(owned(red, Colours::Shown), format!("{red}{RESET}"));
        assert_eq!(owned(red, Colours::Removed), "red and bold");
        assert_eq!(
            owned(red, Colours::WrittenOut),
            "\\x1b[31mred\\x1b[0m and \\x1b[1;38;5;203mbold\\x1b[0m"
        );
    }

    #[test]
    fn codes_that_move_things_are_written_out_in_every_mode() {
        let cases = [
            ("\x1b[2J", "\\x1b[2J"),
            ("\x1b]0;title\x07", "\\x1b]0;title\\x07"),
            ("\x1b[1;1H", "\\x1b[1;1H"),
            ("\u{9b}31m", "\\u{9b}31m"),
            ("bell\x07", "bell\\x07"),
            ("back\x08", "back\\x08"),
            ("delete\x7f", "delete\\x7f"),
            ("\x1bc", "\\x1bc"),
        ];
        for colours in ALL {
            for (message, written) in cases {
                assert_eq!(owned(message, colours), written, "{message:?} {colours:?}");
            }
        }
    }

    #[test]
    fn a_carriage_return_goes_and_line_breaks_and_tabs_stay() {
        for colours in ALL {
            assert_eq!(owned("one\r\ntwo\tthree\r", colours), "one\ntwo\tthree");
        }
    }

    #[test]
    fn a_colour_code_cut_off_at_the_end_is_left_out() {
        assert_eq!(owned("end\x1b[38;5", Colours::Shown), "end");
        assert_eq!(owned("end\x1b[", Colours::Removed), "end");
        assert_eq!(owned("end\x1b", Colours::Removed), "end");
        assert_eq!(owned("end\x1b[38;5", Colours::WrittenOut), "end\\x1b[38;5");
    }

    #[test]
    fn an_overlong_or_odd_colour_code_is_written_out() {
        let overlong = format!("\x1b[{}m", "1;".repeat(MAX_COLOUR_CODE));
        let written = owned(&overlong, Colours::Shown);
        assert!(written.starts_with("\\x1b[1;1;") && !written.contains(ESCAPE));
        assert_eq!(owned("\x1b[3a1m", Colours::Shown), "\\x1b[3a1m");
        assert_eq!(owned("\x1b[?25l", Colours::Removed), "\\x1b[?25l");
        assert_eq!(owned("\x1b[m", Colours::Removed), "");
        let longest = format!("\x1b[{}m", "1".repeat(MAX_COLOUR_CODE - 3));
        assert_eq!(owned(&longest, Colours::Removed), "");
    }

    #[test]
    fn plain_text_is_borrowed_as_it_is() {
        for message in [
            "Ana joined · #1",
            "Größe 名前 🚗",
            "two\nlines\tand a tab",
            "",
        ] {
            for colours in ALL {
                assert!(matches!(safe(message, colours), Cow::Borrowed(same) if same == message));
            }
        }
        assert_eq!(owned("Größe\x07 名前", Colours::Removed), "Größe\\x07 名前");
    }
}
