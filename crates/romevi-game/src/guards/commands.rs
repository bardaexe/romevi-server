// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`); uses the
// ported code pieces of `code.rs`.

//! The deferred command queue (`+0x2425D0`, 11 callers): a ring of commands other threads run
//! later. Its header holds u16 indexes: read `+0x10`, write `+0x12`, committed `+0x14`, and the
//! capacity `+0x16`. It takes the next write slot first and only then finds the ring full, and
//! ends the game there (`int3` at `+0x2426C2`). A resource reaches it by calling
//! `DISABLE_AMBIENT_ROAD_POPULATION` (`0x577DA37A39233D5C`, handler `+0x44FE260`) every frame.
//!
//! The guard, at the function's entry: when the next write slot is the read slot
//! (`(write + 1) % capacity == read`) the command is dropped: counted, and the function returns
//! before it takes a slot. The function answers the slot it used; none of its 11 callers reads
//! that (each was read), and a dropped command answers [`NO_SLOT`]. The caller still owns its
//! command and frees it as it does after a queued one. A capacity of 0 is left to the game.

use super::code::{conditional, jump};
use super::plausible::{EQUAL, Register, load, to};

/// The queue's function, and its `int3` on a full ring (a resource calling
/// `DISABLE_AMBIENT_ROAD_POPULATION`, `0x577DA37A39233D5C`, every frame reaches it).
pub(crate) const QUEUE: usize = 0x24_25D0;
pub(crate) const FULL_TRAP: usize = 0x24_26C2;

/// The entry: `push r14; push rsi; push rdi; push rbp; push rbx; sub rsp,0x20;
/// movzx edi,word [rcx+0x16]`.
pub(crate) const ENTRY_AT: usize = QUEUE;
pub(crate) const ENTRY_BYTES: [u8; 14] = [
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x0F, 0xB7, 0x79, 0x16,
];
/// After them: `mov ax,[rcx+0x12]`, the write index read.
pub(crate) const ENTRY_RESUME: usize = 0x24_25DE;
pub(crate) const ENTRY_RESUME_BYTES: [u8; 4] = [0x66, 0x8B, 0x41, 0x12];
/// The full ring's test and trap: `movzx eax,word [rsi+0x10]; cmp ax,dx; jne +1; int3`.
pub(crate) const FULL_TEST: usize = 0x24_26B9;
pub(crate) const FULL_TEST_BYTES: [u8; 10] =
    [0x0F, 0xB7, 0x46, 0x10, 0x66, 0x39, 0xD0, 0x75, 0x01, 0xCC];

/// What a dropped command answers: no slot of a ring holds this index.
pub(crate) const NO_SLOT: u32 = 0xFFFF;

/// `movzx eax,word [rcx+0x12]; inc eax`: the write index, plus one.
const NEXT_WRITE: [u8; 6] = [0x0F, 0xB7, 0x41, 0x12, 0xFF, 0xC0];
/// `movzx r10d,word [rcx+0x16]; test r10d,r10d`: the capacity.
const CAPACITY: [u8; 8] = [0x44, 0x0F, 0xB7, 0x51, 0x16, 0x45, 0x85, 0xD2];
/// `mov r11,rdx; xor edx,edx; div r10d`: the next write slot in `edx`, the command kept in r11.
const NEXT_SLOT: [u8; 8] = [0x49, 0x89, 0xD3, 0x31, 0xD2, 0x41, 0xF7, 0xF2];
/// `movzx eax,word [rcx+0x10]; cmp edx,eax; mov rdx,r11`: compared with the read index, the
/// command back where the function reads it (the `mov` keeps the flags).
const AGAINST_READ: [u8; 9] = [0x0F, 0xB7, 0x41, 0x10, 0x39, 0xC2, 0x4C, 0x89, 0xDA];
/// `lock inc qword [rax]`.
const COUNT: [u8; 4] = [0xF0, 0x48, 0xFF, 0x00];
/// `mov eax, imm32`, `ret`.
const ANSWER: u8 = 0xB8;
const RETURN: u8 = 0xC3;

/// The stub: a full ring drops the command (counted at `dropped`, a u64 of memory that lives as
/// long as the process); otherwise the entry runs and goes on at `resume`.
pub(crate) fn queue(resume: usize, dropped: usize) -> Vec<u8> {
    let mut code = NEXT_WRITE.to_vec();
    code.extend_from_slice(&CAPACITY);
    let no_capacity = conditional(&mut code, EQUAL);
    code.extend_from_slice(&NEXT_SLOT);
    code.extend_from_slice(&AGAINST_READ);
    let full = conditional(&mut code, EQUAL);
    let run = code.len();
    code.extend_from_slice(&ENTRY_BYTES);
    code.extend_from_slice(&jump(resume));
    let drop = code.len();
    load(&mut code, Register::Rax, dropped as u64);
    code.extend_from_slice(&COUNT);
    code.push(ANSWER);
    code.extend_from_slice(&NO_SLOT.to_le_bytes());
    code.push(RETURN);
    to(&mut code, &[no_capacity], run);
    to(&mut code, &[full], drop);
    code
}
