// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`); uses the
// ported code pieces of `code.rs`.

//! The test the engine's guards make of a pointer the game reads through, written once as a
//! piece of stub code: not null, not in the lowest pages, in the lower half of the address space
//! (where every user-mode address is, so canonical) and 8-aligned. And the test that a pointer
//! lies inside a range (a vtable inside the game's image). Each piece leaves near branches whose
//! targets the stub sets once it knows where its failure way is ([`to`]).

use super::code::{conditional, near_target};

/// A general-purpose register, by its number in the instruction encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Register {
    Rax = 0,
    Rcx = 1,
    Rdx = 2,
    Rdi = 7,
    R12 = 12,
    R14 = 14,
}

/// The lowest address a pointer may hold: the system keeps the first 64 KiB unmapped, so
/// anything below is null or a small number read as one.
pub(crate) const LOWEST: u32 = 0x1_0000;
/// The bits a pointer to 8-byte data has clear.
const ALIGNMENT_BITS: u32 = 7;
/// An address shifted right by this many bits is 0 in the lower half of the address space.
const LOWER_HALF_BITS: u8 = 47;

/// `REX.W`: the prefix of a 64-bit operation.
const REX_W: u8 = 0x48;
/// The prefix bit that extends the ModRM `reg` field to r8 to r15.
const REX_R: u8 = 0x04;
/// The prefix bit that extends the ModRM `rm` field (or the opcode's register) to r8 to r15.
const REX_B: u8 = 0x01;
/// ModRM with both operands registers.
const MOD_REGISTER: u8 = 0xC0;

/// `jb`, `jae`, `jne` as the second byte of their near forms (`0F 8x rel32`).
pub(crate) const BELOW: u8 = 0x82;
pub(crate) const ABOVE_OR_EQUAL: u8 = 0x83;
pub(crate) const EQUAL: u8 = 0x84;
pub(crate) const NOT_EQUAL: u8 = 0x85;

impl Register {
    /// The low three bits of its number, as ModRM and the opcode hold them.
    fn low(self) -> u8 {
        self as u8 & 7
    }

    /// Whether it needs a prefix bit (r8 to r15).
    fn high(self) -> bool {
        self as u8 >= 8
    }

    /// `REX.W` with the `rm` field's extension for this register.
    fn rex_rm(self) -> u8 {
        REX_W | if self.high() { REX_B } else { 0 }
    }
}

/// `mov register, value` (64-bit immediate).
pub(crate) fn load(code: &mut Vec<u8>, register: Register, value: u64) {
    code.extend_from_slice(&[register.rex_rm(), 0xB8 + register.low()]);
    code.extend_from_slice(&value.to_le_bytes());
}

/// `mov to, from` (64-bit).
pub(crate) fn copy(code: &mut Vec<u8>, to: Register, from: Register) {
    let prefix = to.rex_rm() | if from.high() { REX_R } else { 0 };
    code.extend_from_slice(&[prefix, 0x89, MOD_REGISTER | from.low() << 3 | to.low()]);
}

/// `cmp left, right` (64-bit).
pub(crate) fn compare(code: &mut Vec<u8>, left: Register, right: Register) {
    let prefix = left.rex_rm() | if right.high() { REX_R } else { 0 };
    code.extend_from_slice(&[prefix, 0x39, MOD_REGISTER | right.low() << 3 | left.low()]);
}

/// `cmp register, value` (32-bit immediate, sign-extended).
fn compare_value(code: &mut Vec<u8>, register: Register, value: u32) {
    code.extend_from_slice(&[
        register.rex_rm(),
        0x81,
        MOD_REGISTER | 7 << 3 | register.low(),
    ]);
    code.extend_from_slice(&value.to_le_bytes());
}

/// `test register, value` (32-bit immediate, sign-extended).
fn test_value(code: &mut Vec<u8>, register: Register, value: u32) {
    code.extend_from_slice(&[register.rex_rm(), 0xF7, MOD_REGISTER | register.low()]);
    code.extend_from_slice(&value.to_le_bytes());
}

/// `shr register, count`.
fn shift_right(code: &mut Vec<u8>, register: Register, count: u8) {
    code.extend_from_slice(&[
        register.rex_rm(),
        0xC1,
        MOD_REGISTER | 5 << 3 | register.low(),
    ]);
    code.push(count);
}

/// The test of `pointer`: branches to the failure way when it is null or in the lowest pages,
/// not 8-aligned, or not in the lower half. `scratch` is overwritten; flags change. Where the
/// branches' targets go, for [`to`].
pub(crate) fn pointer(code: &mut Vec<u8>, pointer: Register, scratch: Register) -> Vec<usize> {
    let mut failures = Vec::new();
    compare_value(code, pointer, LOWEST);
    failures.push(conditional(code, BELOW));
    test_value(code, pointer, ALIGNMENT_BITS);
    failures.push(conditional(code, NOT_EQUAL));
    copy(code, scratch, pointer);
    shift_right(code, scratch, LOWER_HALF_BITS);
    failures.push(conditional(code, NOT_EQUAL));
    failures
}

/// The test that `value` lies in `range` (its end not included): branches to the failure way
/// when it does not. `scratch` is overwritten; flags change.
pub(crate) fn inside(
    code: &mut Vec<u8>,
    value: Register,
    scratch: Register,
    range: std::ops::Range<usize>,
) -> Vec<usize> {
    load(code, scratch, range.start as u64);
    compare(code, value, scratch);
    let below = conditional(code, BELOW);
    load(code, scratch, range.end as u64);
    compare(code, value, scratch);
    vec![below, conditional(code, ABOVE_OR_EQUAL)]
}

/// The branches at `failures` lead to `target`, an offset in `code`.
pub(crate) fn to(code: &mut [u8], failures: &[usize], target: usize) {
    for &displacement in failures {
        near_target(code, displacement, target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_are_encoded_as_the_processor_reads_them() {
        let mut code = Vec::new();
        copy(&mut code, Register::Rcx, Register::R14);
        assert_eq!(code, [0x4C, 0x89, 0xF1], "mov rcx,r14");
        code.clear();
        copy(&mut code, Register::R12, Register::Rax);
        assert_eq!(code, [0x49, 0x89, 0xC4], "mov r12,rax");
        code.clear();
        compare(&mut code, Register::Rax, Register::R12);
        assert_eq!(code, [0x4C, 0x39, 0xE0], "cmp rax,r12");
        code.clear();
        load(&mut code, Register::R14, 0x1122_3344_5566_7788);
        assert_eq!(code[..2], [0x49, 0xBE], "mov r14,imm64");
        code.clear();
        compare_value(&mut code, Register::Rdx, LOWEST);
        assert_eq!(code, [0x48, 0x81, 0xFA, 0, 0, 1, 0], "cmp rdx,10000h");
        code.clear();
        test_value(&mut code, Register::R14, ALIGNMENT_BITS);
        assert_eq!(code, [0x49, 0xF7, 0xC6, 7, 0, 0, 0], "test r14,7");
        code.clear();
        shift_right(&mut code, Register::R12, LOWER_HALF_BITS);
        assert_eq!(code, [0x49, 0xC1, 0xEC, 47], "shr r12,47");
    }
}
