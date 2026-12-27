// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's value, 0x30 bytes, as the game's instance making builds one on its stack
//! (`+0x40420F0`): two link words (all bits set while unlinked), the object interface (none for
//! plain values), the type, the data and one more word. A value the player gives back may be
//! managed ([`MANAGED`], a string or an object it owns): it is read, then let go with
//! [`super::VALUE_RELEASE`].

use std::ffi::CStr;

/// The type of a value (`+0x18`): undefined, null, a boolean, a signed and an unsigned integer,
/// a number (f64), a string (a C string), a wide string.
pub mod kind {
    pub const UNDEFINED: u32 = 0;
    pub const NULL: u32 = 1;
    pub const BOOLEAN: u32 = 2;
    pub const INTEGER: u32 = 3;
    pub const UNSIGNED: u32 = 4;
    pub const NUMBER: u32 = 5;
    pub const STRING: u32 = 6;
}
/// The type's bit for a value the player owns (a string or an object from the movie).
pub const MANAGED: u32 = 0x40;
/// The bits of the type that name the kind (the release masks the type with 0x8F: the kind, and
/// the bit that asks the player to convert).
pub const KIND_BITS: u32 = 0x0F;
/// The value's two link words while it is in no list.
const UNLINKED: u64 = u64::MAX;
/// The longest string a value of ours carries, and a read one is cut to, in bytes.
pub const MOST_TEXT: usize = 1024;

/// The value in memory.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Value {
    pub links: [u64; 2],
    pub interface: u64,
    pub kind: u32,
    pub padding: u32,
    pub data: u64,
    pub extra: u64,
}

const _: () = assert!(std::mem::size_of::<Value>() == 0x30);
const _: () = assert!(std::mem::offset_of!(Value, kind) == 0x18);
const _: () = assert!(std::mem::offset_of!(Value, data) == 0x20);

/// A value as the framework passes it: nothing, a boolean, a number or text.
#[derive(Clone, Debug, PartialEq)]
pub enum Plain {
    Nil,
    Bool(bool),
    Number(f64),
    Text(String),
}

impl Value {
    /// An undefined value, ready to be filled by the player.
    pub fn empty() -> Self {
        Self {
            links: [UNLINKED; 2],
            interface: 0,
            kind: kind::UNDEFINED,
            padding: 0,
            data: 0,
            extra: 0,
        }
    }

    /// The value of `plain`; text points at `text`, which must outlive every use of the value
    /// (the caller keeps it: [`text_of`]).
    pub fn of(plain: &Plain, text: Option<&CStr>) -> Self {
        let mut value = Self::empty();
        match plain {
            Plain::Nil => value.kind = kind::NULL,
            Plain::Bool(on) => {
                value.kind = kind::BOOLEAN;
                value.data = u64::from(*on);
            }
            Plain::Number(number) => {
                value.kind = kind::NUMBER;
                value.data = number.to_bits();
            }
            Plain::Text(_) => match text {
                Some(text) => {
                    value.kind = kind::STRING;
                    value.data = text.as_ptr() as u64;
                }
                None => value.kind = kind::NULL,
            },
        }
        value
    }

    /// Whether the player owns what the value holds (it must be let go after reading).
    pub fn managed(&self) -> bool {
        self.kind & MANAGED != 0
    }

    /// The plain value; `read` copies the C string at an address (at most [`MOST_TEXT`] bytes), and
    /// `word` reads the address a managed string keeps its C string at. Objects and anything else
    /// are nil.
    pub fn plain(&self, word: impl Fn(u64) -> u64, read: impl Fn(u64) -> Option<String>) -> Plain {
        match self.kind & KIND_BITS {
            kind::BOOLEAN => Plain::Bool(self.data as u8 != 0),
            kind::INTEGER => Plain::Number(f64::from(self.data as u32 as i32)),
            kind::UNSIGNED => Plain::Number(f64::from(self.data as u32)),
            kind::NUMBER => Plain::Number(f64::from_bits(self.data)),
            kind::STRING if self.data != 0 => {
                let text = if self.managed() {
                    word(self.data)
                } else {
                    self.data
                };
                if text == 0 {
                    Plain::Nil
                } else {
                    read(text).map_or(Plain::Nil, Plain::Text)
                }
            }
            _ => Plain::Nil,
        }
    }
}

/// The C string a [`Plain::Text`] is passed as: cut to [`MOST_TEXT`] bytes at a character's end,
/// up to its first NUL. None for any other value.
pub fn text_of(plain: &Plain) -> Option<std::ffi::CString> {
    let Plain::Text(text) = plain else {
        return None;
    };
    let mut end = text.find('\0').unwrap_or(text.len()).min(MOST_TEXT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    std::ffi::CString::new(&text[..end]).ok()
}
