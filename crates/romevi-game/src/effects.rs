// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's screen effects that are running, and stopping one: for the death look.
//!
//! The running effects are a list: its first node's pointer at [`HEAD`], the list's end at
//! [`END`] (the address itself, which the last node points at), each node's next at
//! [`NEXT`]. A node's group is the u32 at [`GROUP`] (`+0x29101F8` compares it); its effect's
//! hash is the u32 two pointers deep from its first field (`+0x28E0047`: `mov rdx,[rax];
//! mov rdx,[rdx]; cmp [rdx],esi`). [`STOP`] (`hash` in `ecx`, `group` in `edx`) queues a stop
//! of that effect in that group under the effects' own lock, as `_ANIMPOSTFX_STOP_STACKHASH_POSTFX`
//! (`0x0A91EC79125A3413`) does for group `0x14` only.
//!
//! Which effects make the death look ([`DEATH_LOOK`]) is still to confirm in the game: the
//! framework logs what the list holds when asked (`screens list`), so the table can be put
//! right.

use crate::image::{HEAP, Image};

/// The list's first node, its end, and where a node keeps the next.
pub const HEAD: u64 = 0xAB7_6268;
pub const END: u64 = 0xAB7_6270;
pub const NEXT: u64 = 0x108;
/// Where a node keeps its group.
pub const GROUP: u64 = 0xEC;
/// The stop: `fn(hash: u32, group: u32)`.
pub const STOP: u64 = 0xB2_C820;
/// The stop's first bytes: `push r15; push r14; push r13; push r12; push rsi; push rdi;
/// push rbp; push rbx; sub rsp,0x38; mov edi,edx`.
pub const STOP_ENTRY: [u8; 18] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x38,
    0x89, 0xD7,
];

/// The most nodes walked.
pub const MAX_EFFECTS: usize = 256;

/// The group whose every effect is part of the death look (to confirm in the game).
pub const DEATH_GROUP: u32 = 0xC;
/// The effects of group 0 that are part of it (to confirm in the game).
pub const DEATH_LOOK: [(u32, u32); 2] = [(0x2772_8287, 0), (0x27B8_6BE7, 0)];

/// One running effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect {
    pub hash: u32,
    pub group: u32,
}

/// Whether `effect` is part of the death look.
pub fn death_look(effect: Effect) -> bool {
    effect.group == DEATH_GROUP || DEATH_LOOK.contains(&(effect.hash, effect.group))
}

/// The running effects, at most [`MAX_EFFECTS`]; the walk stops at a node it cannot read.
pub fn running(image: &Image) -> Vec<Effect> {
    let end = image.at(END);
    let mut effects = Vec::new();
    let mut node = image.read_u64(image.at(HEAD));
    while let Some(at) = node.filter(|at| *at != end && HEAP.contains(at)) {
        if effects.len() >= MAX_EFFECTS {
            break;
        }
        let hash = image
            .read_u64(at)
            .and_then(|first| image.read_u64(first))
            .and_then(|second| image.read_u32(second));
        let (Some(hash), Some(group)) = (hash, image.read_u32(at + GROUP)) else {
            break;
        };
        effects.push(Effect { hash, group });
        node = image.read_u64(at + NEXT);
    }
    effects
}

/// Whether the stop is this build's.
pub fn same_build(image: &Image) -> bool {
    image.read::<{ STOP_ENTRY.len() }>(image.at(STOP)) == Some(STOP_ENTRY)
}

#[repr(C)]
struct Stop {
    function: u64,
    hash: u32,
    group: u32,
}

unsafe extern "C" fn stop_one(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `Stop` on `stop`'s stack, its function the game's.
    unsafe {
        let call = &*argument.cast::<Stop>();
        let function: unsafe extern "C" fn(u32, u32) = std::mem::transmute(call.function as usize);
        function(call.hash, call.group);
    }
}

/// Ask the game to stop `effect`; `false` when the stop is not this build's or faulted.
///
/// # Safety
/// On the game's main thread, inside the framework's script scope.
pub unsafe fn stop(image: &Image, effect: Effect) -> bool {
    if !same_build(image) {
        return false;
    }
    let mut call = Stop {
        function: image.at(STOP),
        hash: effect.hash,
        group: effect.group,
    };
    // SAFETY: the caller's promise; `call` lives on this frame through the call.
    unsafe { crate::guard::call(stop_one, (&raw mut call).cast()) }.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_death_look_is_its_group_and_two_effects() {
        assert!(death_look(Effect {
            hash: 1,
            group: DEATH_GROUP
        }));
        assert!(death_look(Effect {
            hash: 0x2772_8287,
            group: 0
        }));
        assert!(!death_look(Effect {
            hash: 0x2772_8287,
            group: 1
        }));
        assert!(!death_look(Effect { hash: 7, group: 0 }));
    }
}
