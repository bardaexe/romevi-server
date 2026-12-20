// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's script string object, as the handlers of `ScriptString` parameters read it.
//!
//! A script string is the script machine's array object with one-byte elements: a header of
//! [`HEADER_BYTES`], then the characters and a NUL. The layout is the one the game's own string
//! constructor (image `+0x6B19E0`, build 1.0.2.1) and the array header writer it calls
//! (`+0x51A4400`) produce. Every handler of a `ScriptString` parameter tests [`OUT_OF_LINE`] in
//! the flags at [`FLAGS_AT`] and takes the characters from [`CHARACTERS_AT`] (or, with the flag
//! set, from the pointer stored there); none reads the class at `+0x00` or the element type at
//! `+0x20`, so those stay zero here, as in a literal before the script machine patches it, and
//! this crate holds no game address.

/// The header's size: the characters start right after it (the array allocator's header size,
/// `+0x51A42F0`).
pub(super) const HEADER_BYTES: usize = 0x28;
/// The count: the text's length in bytes, without the NUL (`u32`, written by `+0x6B19E0`).
pub(super) const COUNT_AT: usize = 0x08;
/// The capacity in elements: the length plus the NUL (`u32`, written by `+0x51A4400`).
pub(super) const CAPACITY_AT: usize = 0x0C;
/// The size of one element (`u32`, written by `+0x51A4400`).
pub(super) const ELEMENT_BYTES_AT: usize = 0x10;
/// The flags (`u32`, only the low byte is used); the handlers test [`OUT_OF_LINE`] here.
#[cfg(test)]
pub(super) const FLAGS_AT: usize = 0x14;
/// The element type's kind word (`u64`, copied from the type's `+8` by `+0x51A4400`).
pub(super) const ELEMENT_KIND_AT: usize = 0x18;
/// Where the characters start (inline), or with [`OUT_OF_LINE`] the pointer to them.
pub(super) const CHARACTERS_AT: usize = HEADER_BYTES;
/// One element is one byte: a character.
pub(super) const CHARACTER_BYTES: u32 = 1;
/// The kind word of the character element type, as every string the game makes has it.
pub(super) const CHARACTER_KIND: u64 = 9;
/// The flag that says the elements are out of line, behind a pointer at [`CHARACTERS_AT`]. The
/// game's constructor never sets it on a string, and neither does this module.
#[cfg(test)]
pub(super) const OUT_OF_LINE: u8 = 4;

/// The bytes of the object for a text of `len` bytes: header, characters, NUL.
pub(crate) const fn bytes(len: usize) -> usize {
    HEADER_BYTES + len + 1
}

/// Write the object for `text` into `block`, a zeroed block of [`bytes`]`(text.len())` bytes.
/// The NUL, the class, the flags and the element type are the block's own zeros.
pub(crate) fn write(block: &mut [u8], text: &[u8]) {
    assert_eq!(block.len(), bytes(text.len()), "a script string's block");
    let len = u32::try_from(text.len()).expect("a script string's length is 32 bits");
    let mut put = |at: usize, value: &[u8]| block[at..at + value.len()].copy_from_slice(value);
    put(COUNT_AT, &len.to_le_bytes());
    put(CAPACITY_AT, &(len + 1).to_le_bytes());
    put(ELEMENT_BYTES_AT, &CHARACTER_BYTES.to_le_bytes());
    put(ELEMENT_KIND_AT, &CHARACTER_KIND.to_le_bytes());
    put(CHARACTERS_AT, text);
}

/// What the game's handlers do with a `ScriptString` cell: nothing for 0; otherwise test
/// [`OUT_OF_LINE`], take the characters at [`CHARACTERS_AT`] (or the pointer stored there) and
/// read them up to the NUL.
///
/// # Safety
/// `cell` is 0 or the address of a readable object laid out as above.
#[cfg(test)]
pub(crate) unsafe fn read_as_handler(cell: u64) -> Option<Vec<u8>> {
    if cell == 0 {
        return None;
    }
    let object = cell as *const u8;
    // SAFETY: the caller's promise: the header is readable.
    unsafe {
        let flags = object.add(FLAGS_AT).read();
        let mut characters = object.add(CHARACTERS_AT);
        if flags & OUT_OF_LINE != 0 {
            characters = characters.cast::<*const u8>().read_unaligned();
        }
        Some(
            std::ffi::CStr::from_ptr(characters.cast())
                .to_bytes()
                .to_vec(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MAX_TEXT;

    fn u32_at(block: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(block[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn the_object_has_the_game_s_layout_at_every_length() {
        for len in [0, 1, 15, 16, 39, 40, 41, MAX_TEXT] {
            let text: Vec<u8> = (0..len).map(|i| b'a' + (i % 26) as u8).collect();
            let mut block = vec![0u8; bytes(len)];
            write(&mut block, &text);
            assert_eq!(block.len(), HEADER_BYTES + len + 1);
            assert_eq!(u32_at(&block, COUNT_AT) as usize, len);
            assert_eq!(u32_at(&block, CAPACITY_AT) as usize, len + 1);
            assert_eq!(u32_at(&block, ELEMENT_BYTES_AT), 1);
            assert_eq!(
                u32_at(&block, FLAGS_AT),
                0,
                "{len}: inline, never out of line"
            );
            assert_eq!(block[FLAGS_AT] & OUT_OF_LINE, 0);
            assert_eq!(
                u64::from_le_bytes(
                    block[ELEMENT_KIND_AT..ELEMENT_KIND_AT + 8]
                        .try_into()
                        .unwrap()
                ),
                CHARACTER_KIND
            );
            assert!(block[..8].iter().all(|b| *b == 0), "no class");
            assert!(block[0x20..0x28].iter().all(|b| *b == 0), "no element type");
            assert_eq!(&block[CHARACTERS_AT..CHARACTERS_AT + len], &text[..]);
            assert_eq!(block[CHARACTERS_AT + len], 0, "the NUL");
            // SAFETY: the block is a whole object.
            let read = unsafe { read_as_handler(block.as_ptr() as u64) };
            assert_eq!(read.unwrap(), text);
        }
    }

    #[test]
    fn utf8_goes_through_byte_for_byte() {
        let text = "Grüße, 東京 🚗";
        let mut block = vec![0u8; bytes(text.len())];
        write(&mut block, text.as_bytes());
        assert_eq!(u32_at(&block, COUNT_AT) as usize, text.len());
        assert_ne!(text.len(), text.chars().count());
        // SAFETY: the block is a whole object.
        let read = unsafe { read_as_handler(block.as_ptr() as u64) }.unwrap();
        assert_eq!(read, text.as_bytes());
    }

    #[test]
    fn the_handler_read_follows_the_out_of_line_flag() {
        // The flag the game tests, set by hand: the characters are behind the pointer.
        let characters = b"elsewhere\0";
        let mut block = vec![0u8; HEADER_BYTES + size_of::<u64>()];
        block[FLAGS_AT] = OUT_OF_LINE;
        block[CHARACTERS_AT..CHARACTERS_AT + 8]
            .copy_from_slice(&(characters.as_ptr() as u64).to_le_bytes());
        // SAFETY: the block is a header and an in-bounds pointer to a NUL-terminated text.
        let read = unsafe { read_as_handler(block.as_ptr() as u64) };
        assert_eq!(read.unwrap(), b"elsewhere");
        // SAFETY: 0 is no object.
        assert_eq!(unsafe { read_as_handler(0) }, None);
    }
}
