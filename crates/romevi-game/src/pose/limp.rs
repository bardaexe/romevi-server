// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit d590cac:
// `mods/sixm/src/takeoff.rs` (`RVA_GIVE_PED_NM_MESSAGE`, `GIVE_PED_NM_MESSAGE_BYTES`,
// `HASH_NM_RELAX_TASK`, `NmRagdollParams` and its `relax`) and `mods/sixm/src/world.rs`
// (`trigger_nm_ragdoll`). FasterMP's files say of these: "Portions ported from GotTwoApples
// (https://github.com/TideOPL/GotTwoApples), mp/src/sync/players/track.rs and
// crates/gottwoapples-game/src/ped.rs, by TideOPL, GPL-3.0-or-later." Changed by the ROME VI
// contributors, 2026: the entry's bytes are read with the runtime's guarded read and checked
// once, with a line in the log; the ped is found through the game's own lookup of a script
// value (`crate::hooks::entity_address`) instead of a walk of the pool; the function is called
// under the native lock through the guarded call, as the skeleton's getter is; letting the ped
// ragdoll at all is the caller's (`SET_PED_CAN_RAGDOLL`); named constants; tests.

//! A ped made to go limp for a time, through the game's own message to its body's physics (its
//! "natural motion"): a relax task with a shortest and a longest time, after which the game
//! gets the ped up by itself. The function and its bytes hold for build 1.0.2.1 only; on any
//! other, [`known`] is false and nothing is called.

use std::sync::OnceLock;

use crate::image::Image;

/// `give_nm_message(ped, *const Message) -> u8`: hands a ped's physics a message, nonzero when
/// it took it. Its offset from the title's base on build 1.0.2.1 (FasterMP's
/// `RVA_GIVE_PED_NM_MESSAGE`).
pub const GIVE_NM_MESSAGE: u64 = 0x4BE_4600;

/// The first 16 bytes of [`GIVE_NM_MESSAGE`] on build 1.0.2.1 (FasterMP's
/// `GIVE_PED_NM_MESSAGE_BYTES`): it saves seven registers and makes its frame.
pub const GIVE_NM_MESSAGE_ENTRY: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xB8,
];

/// The relax task's hash, the message that lets the ped go limp (FasterMP's
/// `HASH_NM_RELAX_TASK`).
pub const RELAX_TASK: u32 = 0x1D38_1118;

/// How long a message block is, in bytes (FasterMP's `NmRagdollParams`); the game reads it at a
/// 16-byte boundary.
pub const MESSAGE_BYTES: usize = 0x90;
/// Where the message's task hash is in the block.
pub const TASK_AT: usize = 0x0;
/// Where its shortest time, in milliseconds, is.
pub const SHORTEST_AT: usize = 0x4;
/// Where its longest time, in milliseconds, is.
pub const LONGEST_AT: usize = 0x8;

/// A message to a ped's physics, as [`GIVE_NM_MESSAGE`] reads it; zero past its fields.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message(pub [u8; MESSAGE_BYTES]);

impl Message {
    /// Go limp for at least `shortest_ms` and at most `longest_ms` milliseconds.
    pub fn relax(shortest_ms: i32, longest_ms: i32) -> Self {
        let mut block = [0u8; MESSAGE_BYTES];
        let mut put =
            |at: usize, bytes: [u8; 4]| block[at..at + bytes.len()].copy_from_slice(&bytes);
        put(TASK_AT, RELAX_TASK.to_le_bytes());
        put(SHORTEST_AT, shortest_ms.to_le_bytes());
        put(LONGEST_AT, longest_ms.to_le_bytes());
        Self(block)
    }
}

/// Whether bytes read at the function's entry are this build's.
pub fn entry_is(read: Option<[u8; GIVE_NM_MESSAGE_ENTRY.len()]>) -> bool {
    read == Some(GIVE_NM_MESSAGE_ENTRY)
}

/// Whether this game is the build the function was read from: its entry's bytes match. Read
/// once; the answer is written to the log.
pub fn known(image: &Image) -> bool {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    *KNOWN.get_or_init(|| {
        let known = entry_is(image.read(image.at(GIVE_NM_MESSAGE)));
        if known {
            tracing::info!("limp: the ped message at +{GIVE_NM_MESSAGE:#X} matched its bytes");
        } else {
            tracing::warn!(
                "limp: the ped message at +{GIVE_NM_MESSAGE:#X} does not start with the bytes it should; shared peds cannot fall in this game"
            );
        }
        known
    })
}

/// One call of the function, under the native lock.
#[repr(C)]
struct Give {
    lock: u64,
    acquire: u64,
    release: u64,
    function: u64,
    ped: u64,
    message: *const Message,
    taken: u8,
}

unsafe extern "C" fn give_call(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `Give` on `relax`'s stack, its functions the game's, the message
    // the caller's own block, which lives through the call.
    unsafe {
        let call = &mut *argument.cast::<Give>();
        let lock: unsafe extern "C" fn(u64) = std::mem::transmute(call.acquire as usize);
        let unlock: unsafe extern "C" fn(u64) = std::mem::transmute(call.release as usize);
        let give: unsafe extern "C" fn(u64, *const Message) -> u8 =
            std::mem::transmute(call.function as usize);
        lock(call.lock);
        call.taken = give(call.ped, call.message);
        unlock(call.lock);
    }
}

/// Make the ped at `ped` (an entity address, `crate::hooks::entity_address`) go limp for
/// `shortest_ms` to `longest_ms` milliseconds; whether the game took it. False, with nothing
/// called, when [`known`] is false. The ped must be let ragdoll first (`SET_PED_CAN_RAGDOLL`).
///
/// # Safety
/// On the game's main thread, from the frame tick; `ped` is a live ped found this frame.
pub unsafe fn relax(image: &Image, ped: u64, shortest_ms: i32, longest_ms: i32) -> bool {
    if !known(image) {
        return false;
    }
    let message = Message::relax(shortest_ms, longest_ms);
    let mut call = Give {
        lock: image.at(crate::lock::SCRIPT_LOCK),
        acquire: image.at(crate::lock::ACQUIRE),
        release: image.at(crate::lock::RELEASE),
        function: image.at(GIVE_NM_MESSAGE),
        ped,
        message: &raw const message,
        taken: 0,
    };
    let before = crate::lock::state(image);
    // SAFETY: the caller's promise; the function's entry bytes matched (`known`); `call` and
    // `message` live on this frame through the call. A fault ends the call through the guard,
    // and then the game: it faulted holding the native lock.
    if let Err(fault) = unsafe { crate::guard::call(give_call, (&raw mut call).cast()) } {
        crate::natives::fault_checked(image, None, before, fault);
        return false;
    }
    call.taken != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_a_16_aligned_block_with_its_task_and_times_first() {
        assert_eq!(size_of::<Message>(), MESSAGE_BYTES);
        assert_eq!(align_of::<Message>(), 16);
        let message = Message::relax(1500, 4000);
        let word = |at: usize| u32::from_le_bytes(message.0[at..at + 4].try_into().unwrap());
        assert_eq!(word(TASK_AT), RELAX_TASK);
        assert_eq!(word(SHORTEST_AT), 1500);
        assert_eq!(word(LONGEST_AT), 4000);
        assert!(message.0[LONGEST_AT + 4..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn only_this_builds_entry_is_known() {
        assert!(entry_is(Some(GIVE_NM_MESSAGE_ENTRY)));
        assert!(!entry_is(None), "unreadable");
        for at in 0..GIVE_NM_MESSAGE_ENTRY.len() {
            let mut other = GIVE_NM_MESSAGE_ENTRY;
            other[at] ^= 0x01;
            assert!(!entry_is(Some(other)), "byte {at} differs");
        }
    }
}
