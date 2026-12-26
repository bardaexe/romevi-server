// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A function's first bytes, read as instructions that can move: a detour copies whole
//! instructions from the entry to a trampoline of its own, which runs them elsewhere, so only
//! those whose meaning does not depend on where they stand are taken (no jump, no call, no
//! address relative to the instruction).
//!
//! The forms known here are the ones compilers open a function with: pushing a register,
//! making room on the stack, keeping a register on the stack and copying one register to
//! another. Anything else stops the reading, and an entry that is not [`JUMP_BYTES`] long by
//! then is not moved at all.

/// The bytes a near jump takes, which a detour writes over the entry.
pub const JUMP_BYTES: usize = 5;

/// `push r64`, `50+r`.
const PUSH: std::ops::RangeInclusive<u8> = 0x50..=0x57;
/// The REX prefix that reaches r8 to r15 in a push.
const REX_B: u8 = 0x41;
/// REX prefixes of a 64-bit operation (W set), with or without R and B.
const REX_W: [u8; 4] = [0x48, 0x49, 0x4C, 0x4D];
/// The plain 64-bit prefix, the only one `sub rsp` takes.
const REX_W_PLAIN: u8 = 0x48;
/// `sub r/m64, imm8` and `sub r/m64, imm32`, with ModRM `EC` (`/5`, rsp).
const SUB_IMM8: u8 = 0x83;
const SUB_IMM32: u8 = 0x81;
const MODRM_SUB_RSP: u8 = 0xEC;
/// `mov r/m64, r64`, `mov r64, r/m64` and `lea r64, m`.
const MOV_TO: u8 = 0x89;
const MOV_FROM: u8 = 0x8B;
const LEA: u8 = 0x8D;
/// ModRM's mode: register to register, and memory with an 8-bit displacement.
const MODE_REGISTER: u8 = 0b11;
const MODE_DISP8: u8 = 0b01;
/// ModRM's r/m field when a SIB byte follows, and the SIB of `[rsp]` alone.
const RM_SIB: u8 = 0b100;
const SIB_RSP: u8 = 0x24;

/// How many of `code`'s first bytes are whole instructions that can move, once they cover at
/// least [`JUMP_BYTES`]; none when an instruction before that is not of a known form.
pub fn movable(code: &[u8]) -> Option<usize> {
    let mut length = 0;
    while length < JUMP_BYTES {
        length += instruction(code.get(length..)?)?;
    }
    Some(length)
}

/// The length of the instruction `code` starts with, when it is of a known form.
fn instruction(code: &[u8]) -> Option<usize> {
    match *code {
        [first, ..] if PUSH.contains(&first) => Some(1),
        [REX_B, second, ..] if PUSH.contains(&second) => Some(2),
        [REX_W_PLAIN, SUB_IMM8, MODRM_SUB_RSP, _, ..] => Some(4),
        [REX_W_PLAIN, SUB_IMM32, MODRM_SUB_RSP, _, _, _, _, ..] => Some(7),
        [rex, opcode, modrm, ..] if REX_W.contains(&rex) => operand(opcode, modrm, code.get(3..)?),
        _ => None,
    }
}

/// The length of a REX.W `mov` or `lea` with this opcode and ModRM, `rest` the bytes after the
/// ModRM: a register to a register, or a register and `[rsp + disp8]`.
fn operand(opcode: u8, modrm: u8, rest: &[u8]) -> Option<usize> {
    let (mode, rm) = (modrm >> 6, modrm & 0b111);
    match (opcode, mode, rm, rest) {
        (MOV_TO | MOV_FROM, MODE_REGISTER, _, _) => Some(3),
        (MOV_TO | MOV_FROM | LEA, MODE_DISP8, RM_SIB, [SIB_RSP, _, ..]) => Some(5),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_openings_of_functions_are_read_whole() {
        // push rsi; push rdi; sub rsp, 28h
        assert_eq!(
            movable(&[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0xCC]),
            Some(6)
        );
        // mov [rsp+8], rbx; push rdi; ...
        assert_eq!(movable(&[0x48, 0x89, 0x5C, 0x24, 0x08, 0x57]), Some(5));
        // push r14; push rbx; sub rsp, 158h
        assert_eq!(
            movable(&[0x41, 0x56, 0x53, 0x48, 0x81, 0xEC, 0x58, 0x01, 0, 0]),
            Some(10)
        );
        // push rbp; mov rbp, rsp; push rbx
        assert_eq!(movable(&[0x55, 0x48, 0x89, 0xE5, 0x53, 0x90]), Some(5));
        // lea rbp, [rsp-1]; ...
        assert_eq!(movable(&[0x48, 0x8D, 0x6C, 0x24, 0xFF, 0x90]), Some(5));
    }

    #[test]
    fn what_depends_on_its_place_or_is_unknown_is_not_moved() {
        // jmp rel32 (a runtime's jump), call rel32, a rip-relative load.
        assert_eq!(movable(&[0xE9, 1, 2, 3, 4, 0x90]), None);
        assert_eq!(movable(&[0x56, 0xE8, 1, 2, 3, 4]), None);
        assert_eq!(movable(&[0x48, 0x8B, 0x05, 1, 2, 3, 4]), None);
        // mov rax, [rcx+8] is not [rsp+disp8]; sub rax, 8 is not rsp.
        assert_eq!(movable(&[0x48, 0x8B, 0x41, 0x08, 0x90, 0x90]), None);
        assert_eq!(movable(&[0x48, 0x83, 0xE8, 0x08, 0x90]), None);
        // Too short to cover a jump.
        assert_eq!(movable(&[0x56, 0x57]), None);
        assert_eq!(movable(&[]), None);
        // An instruction cut short at the end of what was read.
        assert_eq!(movable(&[0x56, 0x57, 0x48, 0x81, 0xEC, 0x58]), None);
    }
}
