// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`code.rs`).

//! A drawn part of a car whose list of layers was freed: seen once, about a minute and a half
//! after many parts of a street car in view were changed. To draw an entity, the game keeps an
//! object for each of its parts, and that object holds the address of the part's list of layers
//! (at `+0x70`) without a reference to it. When the part is taken off, the list goes with it, and
//! a function that asks the drawn object whether it has anything to draw (`+0x116200`) reads the
//! freed list and walks entries that are not there (the fault, at `+0x11622F`).
//!
//! The list is the inside of an object of its own: the object's vtable 8 bytes before the list,
//! then a dword of how many entries it has room for, a dword of how many it holds, the entries.
//! The game's allocator clears the first 8 bytes of a block it frees, so a freed list's vtable
//! word reads 0 until the memory is used again, and whatever uses it next rarely puts a vtable
//! of the game's there. The stub takes the function's own "nothing to draw" way when there is no
//! list, when the word before it is not inside the game's image, or when the list holds more
//! than it has room for; else it runs the replaced instructions as they were. It never refuses a
//! live list, whatever its room, and still bounds the walk.
//!
//! What it does not catch: a list freed in the very moment it is read, and a freed block reused
//! by another object of the game's whose words pass both tests.
//!
//! Put in by a near jump (`near_jumps`), over the bytes below and only while the bytes after
//! them and at the way out are this build's too. Read in this build's own
//! image: the function and its bytes, that nothing branches to the `mov edi` inside the replaced
//! bytes, and that the way out leaves the stack right. In a memory dump of a running game every one
//! of the 322 lists that drawn parts pointed at had the same vtable of the game's (`+0x65462D0`) 8
//! bytes before it and held no more than its room.

use std::ops::Range;

use super::checked::{ZERO, count};
use super::code::{jump, jump_from, land};
use super::plausible::{self, Register};

/// `mov rsi,[rcx+0x70]` (the drawn part's list) then `mov edi,[rsi+4]` (how many it holds), in
/// the function at `+0x116200`. The fault is the read of an entry further on.
pub(crate) const LAYERS_AT: usize = 0x11_6216;
pub(crate) const LAYERS_FAULT: usize = 0x11_622F;
pub(crate) const LAYERS_BYTES: [u8; 7] = [0x48, 0x8B, 0x71, 0x70, 0x8B, 0x7E, 0x04];
/// How many of [`LAYERS_BYTES`] load the list.
const LIST_LOAD: usize = 4;
/// `test rdi,rdi; je` to [`LAYERS_NOTHING`]: the flags are set again right after the replaced
/// bytes, so the stub may change them.
pub(crate) const LAYERS_NEXT: [u8; 5] = [0x48, 0x85, 0xFF, 0x74, 0x2A];
/// `xor eax,eax; add rsp,0x20`: the function's answer for a list with nothing in it.
pub(crate) const LAYERS_NOTHING: usize = 0x11_624C;
pub(crate) const LAYERS_NOTHING_BYTES: [u8; 6] = [0x31, 0xC0, 0x48, 0x83, 0xC4, 0x20];

/// `test rsi,rsi`: the zero flag set when there is no list.
const TEST_LIST: [u8; 3] = [0x48, 0x85, 0xF6];
/// `push rax`, `pop rax`: `rax` kept across the stub's own tests.
const PUSH_RAX: u8 = 0x50;
const POP_RAX: u8 = 0x58;
/// `mov rax,[rsi-8]`: the vtable word of the object the list is the inside of.
const READ_VTABLE: [u8; 4] = [0x48, 0x8B, 0x46, 0xF8];
/// `mov eax,[rsi]`: how many entries the list has room for.
const READ_ROOM: [u8; 2] = [0x8B, 0x06];
/// `cmp [rsi+4],eax`: how many it holds against its room.
const COMPARE_COUNT: [u8; 3] = [0x39, 0x46, 0x04];
/// `ja` (short form): it holds more than it has room for.
const ABOVE: u8 = 0x77;
/// `xor edi,edi`: nothing held, as the game's own way to [`LAYERS_NOTHING`] has it.
const NOTHING_HELD: [u8; 2] = [0x31, 0xFF];

/// [`LAYERS_AT`]: a list that is missing, without a vtable of the game's (`image`) before it, or
/// holding more than its room has nothing to draw. Keeps every register but `rsi` and `rdi` (which
/// the replaced bytes set) and the flags.
pub(crate) fn layers(back: usize, nothing: usize, image: Range<usize>, counter: usize) -> Vec<u8> {
    let mut code = LAYERS_BYTES[..LIST_LOAD].to_vec();
    code.extend_from_slice(&TEST_LIST);
    let no_list = jump_from(&mut code, ZERO);
    code.push(PUSH_RAX);
    code.extend_from_slice(&READ_VTABLE);
    let outside = plausible::inside(&mut code, Register::Rax, Register::Rdi, image);
    code.extend_from_slice(&READ_ROOM);
    code.extend_from_slice(&COMPARE_COUNT);
    let too_many = jump_from(&mut code, ABOVE);
    code.push(POP_RAX);
    code.extend_from_slice(&LAYERS_BYTES[LIST_LOAD..]);
    code.extend_from_slice(&jump(back));
    let freed = code.len();
    plausible::to(&mut code, &outside, freed);
    land(&mut code, too_many);
    code.push(POP_RAX);
    land(&mut code, no_list);
    code.extend_from_slice(&NOTHING_HELD);
    count(&mut code, counter);
    code.extend_from_slice(&jump(nothing));
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_branch_after_the_site_goes_to_the_way_out() {
        let branch = LAYERS_AT
            + LAYERS_BYTES.len()
            + LAYERS_NEXT.len()
            + usize::from(LAYERS_NEXT[LAYERS_NEXT.len() - 1]);
        assert_eq!(branch, LAYERS_NOTHING);
        assert!(LAYERS_FAULT > LAYERS_AT + LAYERS_BYTES.len());
    }
}
