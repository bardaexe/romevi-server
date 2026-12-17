// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/native_guards.rs` (`jump`, `call`, `near_target`, `conditional`, `finish`) and
// `mods/sixm/src/live_pause.rs` (`jump_from`, `land`). Changed by the ROME VI contributors,
// 2026: gathered in one file for the guards and the clock's hooks.

//! The pieces of x86-64 code the guards' stubs and the clock's hooks are made of: jumps and calls
//! to absolute addresses (so a stub may live anywhere), and branches inside a stub whose targets
//! are set once the code after them is known.

/// `jmp [rip+0]`: the opcode and its zero displacement, before the 8-byte address.
pub(crate) const ABSOLUTE_JUMP: [u8; 6] = [0xFF, 0x25, 0, 0, 0, 0];
/// The bytes of an absolute jump: [`ABSOLUTE_JUMP`] and the address.
pub(crate) const JUMP_LEN: usize = 14;
/// The farthest a short jump ([`jump_from`], [`land`]) reaches forward: its offset is a signed
/// byte.
const SHORT_REACH: usize = 0x7F;

/// `jmp [rip]` to `to`.
pub(crate) fn jump(to: usize) -> [u8; JUMP_LEN] {
    let mut bytes = [0u8; JUMP_LEN];
    bytes[..ABSOLUTE_JUMP.len()].copy_from_slice(&ABSOLUTE_JUMP);
    bytes[ABSOLUTE_JUMP.len()..].copy_from_slice(&(to as u64).to_le_bytes());
    bytes
}

/// The address an absolute jump ([`jump`]) at the start of `code` goes to, if it is one.
pub(crate) fn jump_target(code: &[u8]) -> Option<usize> {
    let address = code.get(ABSOLUTE_JUMP.len()..JUMP_LEN)?;
    (code[..ABSOLUTE_JUMP.len()] == ABSOLUTE_JUMP)
        .then(|| u64::from_le_bytes(address.try_into().expect("eight bytes")) as usize)
}

/// Indirect CALL with an embedded target and a jump over its data on return.
/// This preserves the title's existing 32-byte call shadow space.
pub(crate) fn call(to: usize) -> [u8; 16] {
    // call [rip+2]; jmp +8; the address.
    let mut bytes = [0xFF, 0x15, 2, 0, 0, 0, 0xEB, 8, 0, 0, 0, 0, 0, 0, 0, 0];
    bytes[8..].copy_from_slice(&(to as u64).to_le_bytes());
    bytes
}

/// Sets the 32-bit displacement at `displacement` (as [`conditional`] left it) to reach `target`.
pub(crate) fn near_target(code: &mut [u8], displacement: usize, target: usize) {
    let relative = i32::try_from(target as isize - displacement as isize - 4)
        .expect("native guard branch out of range");
    code[displacement..displacement + 4].copy_from_slice(&relative.to_le_bytes());
}

/// A near conditional jump (`0F condition rel32`) whose target is set later with
/// [`near_target`]; where its displacement is.
pub(crate) fn conditional(code: &mut Vec<u8>, condition: u8) -> usize {
    code.extend_from_slice(&[0x0F, condition, 0, 0, 0, 0]);
    code.len() - 4
}

/// A short conditional branch to the absolute failure jump appended last.
pub(crate) fn finish(
    mut code: Vec<u8>,
    branches: &[usize],
    resume: usize,
    failure: usize,
) -> Vec<u8> {
    code.extend_from_slice(&jump(resume));
    for &displacement in branches {
        code[displacement] =
            u8::try_from(code.len() - displacement - 1).expect("short guard branch");
    }
    code.extend_from_slice(&jump(failure));
    code
}

/// A short jump (`op`) whose target is set by [`land`]; where its offset is.
pub(crate) fn jump_from(code: &mut Vec<u8>, op: u8) -> usize {
    code.extend_from_slice(&[op, 0]);
    code.len() - 1
}

/// The short jump at `at` lands here.
pub(crate) fn land(code: &mut [u8], at: usize) {
    let distance = code.len() - (at + 1);
    code[at] = u8::try_from(distance)
        .ok()
        .filter(|&distance| usize::from(distance) <= SHORT_REACH)
        .expect("a short jump");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_jumps_land_where_they_are_set() {
        let mut code = vec![0x90];
        let at = jump_from(&mut code, 0x74);
        code.extend_from_slice(&[0x90; 5]);
        land(&mut code, at);
        assert_eq!(code[1..3], [0x74, 5]);
    }

    #[test]
    fn an_absolute_jump_is_read_back() {
        let to = 0x7FF6_1234_5678;
        assert_eq!(jump_target(&jump(to)), Some(to));
        assert_eq!(jump_target(&[0x90; JUMP_LEN]), None);
        assert_eq!(jump_target(&ABSOLUTE_JUMP), None);
    }

    #[test]
    fn near_branches_count_from_their_end() {
        let mut code = vec![0x48, 0x85, 0xC0];
        let at = conditional(&mut code, 0x84);
        code.extend_from_slice(&[0x90; 10]);
        let target = code.len();
        near_target(&mut code, at, target);
        assert_eq!(code[3..9], [0x0F, 0x84, 10, 0, 0, 0]);
    }
}
