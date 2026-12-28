// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`code.rs`).

//! A start that fails as the loading screen first appears. The game builds each frame's shader
//! values in buffers it hands out in pieces (their addresses at `+0x77AE310`); the graphics
//! setup gives the second its memory. The render thread can draw the loading screen
//! (`+0x4FD1B20`) before that setup has run, and its first drawing step (the call of
//! `+0x122190`) asks the second buffer for room it does not have: the game stops itself (`int3`
//! at `+0x31F50`). Seen in a few of every hundred cold starts on a test machine; the next start
//! went through.
//!
//! The guard, right before that step: while the second buffer has no address, the draw goes on
//! at its own end (`+0x4FD1E83`), as after a finished picture: the picture is presented, the
//! frame limit waits, and the thread that waits for the loading screen gets its answer; only
//! the picture itself is missing, and counted. With an address, the replaced `test rcx,rcx; je`
//! runs as it was.
//!
//! The guard is in before any of the title's threads draws (guards go in before the title
//! runs); in a game started for the story, no guard is put in. The buffer's address is read at
//! `+0x77AE318`: the second of the addresses the piece-giver (`+0x31E30`) indexes from
//! `+0x77AE310` by the buffer's number. No byte check can confirm that: were it 0 for good, the
//! loading screen would show no pictures (the game still starts, and the count says so). Nothing
//! branches to the `je`.

use super::checked::count;
use super::code::{jump, jump_from, land};

pub(crate) const STEP_AT: usize = 0x4FD_1C32;
/// Where the game stopped: the buffer's own `int3`.
pub(crate) const STOP: usize = 0x3_1F50;
/// `test rcx,rcx; je` over the step.
pub(crate) const STEP_BYTES: [u8; 5] = [0x48, 0x85, 0xC9, 0x74, STEP_LEN as u8];
/// `mov dl,1; call +0x122190` (the step), then `mov rcx,[rip+...]`.
pub(crate) const STEP_NEXT: [u8; 10] = [0xB2, 0x01, 0xE8, 0x52, 0x05, 0x15, 0xFB, 0x48, 0x8B, 0x0D];
/// How many bytes the step's `mov dl,1; call` take, which the `je` jumps over.
pub(crate) const STEP_LEN: usize = 7;
/// The draw's end: `call` (the picture presented), `call`, `nop`, `add rsp,0x40`.
pub(crate) const DRAW_END: usize = 0x4FD_1E83;
pub(crate) const DRAW_END_BYTES: [u8; 15] = [
    0xE8, 0xD8, 0xDE, 0x14, 0xFB, 0xE8, 0xD3, 0xD9, 0x14, 0xFB, 0x90, 0x48, 0x83, 0xC4, 0x40,
];
/// Where the second buffer's address is: the second of the addresses at `+0x77AE310`.
pub(crate) const SECOND_BUFFER: usize = 0x77A_E318;

/// `push rax`, `pop rax`, and `cmp qword [rax],0`.
const PUSH_RAX: u8 = 0x50;
const POP_RAX: u8 = 0x58;
const NO_ADDRESS: [u8; 4] = [0x48, 0x83, 0x38, 0x00];
/// `test rcx,rcx`, the first of [`STEP_BYTES`].
const TEST_RCX_LEN: usize = 3;
/// `jz` (short form).
const ZERO: u8 = 0x74;

/// [`STEP_AT`] in the title at `base`: no second buffer, no picture.
pub(crate) fn step(base: usize, counter: usize) -> Vec<u8> {
    let back = base + STEP_AT + STEP_BYTES.len();
    step_with(base + SECOND_BUFFER, back, base + DRAW_END, counter)
}

/// The stub, with the buffer's address at `buffer`: on at `back` (the step) or [`STEP_LEN`]
/// past it (no step), or to `end` without the buffer.
pub(crate) fn step_with(buffer: usize, back: usize, end: usize, counter: usize) -> Vec<u8> {
    let mut code = vec![PUSH_RAX];
    super::plausible::load(&mut code, super::plausible::Register::Rax, buffer as u64);
    code.extend_from_slice(&NO_ADDRESS);
    code.push(POP_RAX);
    let missing = jump_from(&mut code, ZERO);
    code.extend_from_slice(&STEP_BYTES[..TEST_RCX_LEN]);
    let no_step = jump_from(&mut code, ZERO);
    code.extend_from_slice(&jump(back));
    land(&mut code, no_step);
    code.extend_from_slice(&jump(back + STEP_LEN));
    land(&mut code, missing);
    count(&mut code, counter);
    code.extend_from_slice(&jump(end));
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first drawing step, the call [`STEP_NEXT`] makes.
    const FIRST_STEP: usize = 0x12_2190;

    #[test]
    fn the_step_is_the_call_its_je_jumps_over() {
        let call_at = STEP_AT + STEP_BYTES.len() + 2;
        let relative = i32::from_le_bytes(STEP_NEXT[3..7].try_into().unwrap());
        let target = (call_at + 5) as i64 + i64::from(relative);
        assert_eq!(target, FIRST_STEP as i64);
        assert_eq!(call_at + 5 - (STEP_AT + STEP_BYTES.len()), STEP_LEN);
    }
}
