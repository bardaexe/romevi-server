// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`code.rs`).

//! People that lack a part a native reads without looking. A person can be without a part
//! (half made, on the way out, or a simpler kind). `IS_PED_IN_WRITHE` closed the game for a
//! street person in a player's report; the two scenario natives read the same way and were found
//! by reading their code. Each function has an answer of "no" (0), and a missing part goes
//! there. A part that is there but holds rubbish is not caught.
//!
//! Put in by a near jump (`near_jumps`), like the entities' guards (`entity_parts`).

use super::checked::{Checked, TEST_RAX, TEST_RCX, stub};

/// `IS_PED_IN_WRITHE` (`+0x44F4190`) gets a part of the person and reads a flag of it at once
/// (the fault, a read of `0xE5D`). Without the part it answers no (`+0x44F41B4`).
///
/// `mov al,[rax+0xE5D]`: one instruction.
pub(crate) const WRITHE_AT: usize = 0x44F_41A4;
pub(crate) const WRITHE_BYTES: [u8; 6] = [0x8A, 0x80, 0x5D, 0x0E, 0x00, 0x00];
/// `and al,0x40`.
pub(crate) const WRITHE_NEXT: [u8; 2] = [0x24, 0x40];
/// `xor eax,eax`: no.
pub(crate) const WRITHE_NO: usize = 0x44F_41B4;
pub(crate) const WRITHE_NO_BYTES: [u8; 2] = [0x31, 0xC0];

/// [`WRITHE_AT`]: no part, not writhing.
pub(crate) fn writhe(back: usize, no: usize, counter: usize) -> Vec<u8> {
    let checked = Checked {
        first: &[],
        test: &TEST_RAX,
        then: &WRITHE_BYTES,
        missing: &[],
    };
    stub(&checked, back, no, counter)
}

/// The game's search of a task tree for a task of a kind (`+0x4F3EA40`, the tree in `rcx`), which
/// `IS_PED_ACTIVE_IN_SCENARIO` hands the tree of a person's scenario part without a look at
/// it, and which reads it at once. Without a tree it finds nothing: its own answer for a tree
/// with no task (`xor eax,eax; ret` at `+0x4F3EA4E`). The guard "person entering" (`owners`)
/// calls this function too, with a tree it has tested; it runs the same through the guard.
///
/// `mov r8d,[rcx+0x10]; cmp r8d,-1`, the function's start. Whether anything branches to the
/// `cmp` needs reading.
pub(crate) const TREE_AT: usize = 0x4F3_EA40;
pub(crate) const TREE_BYTES: [u8; 8] = [0x44, 0x8B, 0x41, 0x10, 0x41, 0x83, 0xF8, 0xFF];
/// `jne` (near), over [`TREE_NOTHING`].
pub(crate) const TREE_NEXT: [u8; 6] = [0x0F, 0x85, 0x12, 0x00, 0x00, 0x00];
/// `xor eax,eax; ret`: nothing found.
pub(crate) const TREE_NOTHING: usize = 0x4F3_EA4E;
pub(crate) const TREE_NOTHING_BYTES: [u8; 3] = [0x31, 0xC0, 0xC3];

/// [`TREE_AT`]: no tree, no task.
pub(crate) fn tree(back: usize, nothing: usize, counter: usize) -> Vec<u8> {
    let checked = Checked {
        first: &[],
        test: &TEST_RCX,
        then: &TREE_BYTES,
        missing: &[],
    };
    stub(&checked, back, nothing, counter)
}

/// `GET_SCENARIO_POINT_TYPE_PED_IS_USING` (`+0x4FEB630`) loads the task tree of a person's
/// scenario part and reads it (it would fault at `+0x4FEB671`, a read of `0x10`). Without a
/// tree it answers 0 (`+0x4FEB692`).
///
/// `mov rax,[rax+0x650]`: one instruction.
pub(crate) const SCENARIO_AT: usize = 0x4FE_B66A;
pub(crate) const SCENARIO_FAULT: usize = 0x4FE_B671;
pub(crate) const SCENARIO_BYTES: [u8; 7] = [0x48, 0x8B, 0x80, 0x50, 0x06, 0x00, 0x00];
/// `movsxd rcx,dword [rax+0x10]; test rcx,rcx; js`.
pub(crate) const SCENARIO_NEXT: [u8; 8] = [0x48, 0x63, 0x48, 0x10, 0x48, 0x85, 0xC9, 0x78];
/// `xor eax,eax`: 0.
pub(crate) const SCENARIO_NONE: usize = 0x4FE_B692;
pub(crate) const SCENARIO_NONE_BYTES: [u8; 2] = [0x31, 0xC0];

/// [`SCENARIO_AT`]: no tree, no scenario point type.
pub(crate) fn scenario(back: usize, none: usize, counter: usize) -> Vec<u8> {
    let checked = Checked {
        first: &SCENARIO_BYTES,
        test: &TEST_RAX,
        then: &[],
        missing: &[],
    };
    stub(&checked, back, none, counter)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trees_nothing_is_where_its_branch_falls_through() {
        assert_eq!(TREE_AT + TREE_BYTES.len() + TREE_NEXT.len(), TREE_NOTHING);
    }
}
