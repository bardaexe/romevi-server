// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`code.rs`).

//! The form most of the missing-part guards' stubs share: a test that sets the zero flag when
//! the part is missing (and keeps every register), the replaced instructions when it is there,
//! then on to the code after them; and when it is missing, a count and the function's own way
//! out. Everything is written in place, so the stub changes nothing but where the game goes when
//! the part is missing.

use super::code::{jump, jump_from, land};

/// `test rax,rax`, `test rcx,rcx`: the zero flag set when the register is null.
pub(crate) const TEST_RAX: [u8; 3] = [0x48, 0x85, 0xC0];
pub(crate) const TEST_RCX: [u8; 3] = [0x48, 0x85, 0xC9];
/// `jz` (short form).
pub(crate) const ZERO: u8 = 0x74;
/// `pushfq`, `popfq`: the flags kept on the stack across a test of the stub's own.
pub(crate) const PUSH_FLAGS: u8 = 0x9C;
pub(crate) const POP_FLAGS: u8 = 0x9D;

/// One stub of this form.
pub(crate) struct Checked<'a> {
    /// What runs first, on both ways: the replaced instructions that load what is tested, or
    /// nothing.
    pub(crate) first: &'a [u8],
    /// Sets the zero flag when the part is missing; keeps every register.
    pub(crate) test: &'a [u8],
    /// The rest of the replaced instructions, run when the part is there.
    pub(crate) then: &'a [u8],
    /// Run on the missing way before it leaves: the registers as the way out has them.
    pub(crate) missing: &'a [u8],
}

/// The stub: `first`, `test`, then `then` and on to `back`; or, missing, `missing`, one more in
/// the u64 at `counter` (nothing counted when it is 0) and on to `exit`.
pub(crate) fn stub(checked: &Checked<'_>, back: usize, exit: usize, counter: usize) -> Vec<u8> {
    let mut code = checked.first.to_vec();
    code.extend_from_slice(checked.test);
    let missing = jump_from(&mut code, ZERO);
    code.extend_from_slice(checked.then);
    code.extend_from_slice(&jump(back));
    land(&mut code, missing);
    code.extend_from_slice(checked.missing);
    count(&mut code, counter);
    code.extend_from_slice(&jump(exit));
    code
}

/// One more in the u64 at `counter`, every register kept but the flags: `push rax; mov rax,
/// counter; lock inc qword [rax]; pop rax`. Nothing when `counter` is 0 (no memory for it).
pub(crate) fn count(code: &mut Vec<u8>, counter: usize) {
    if counter == 0 {
        return;
    }
    code.extend_from_slice(&[0x50, 0x48, 0xB8]);
    code.extend_from_slice(&(counter as u64).to_le_bytes());
    code.extend_from_slice(&[0xF0, 0x48, 0xFF, 0x00, 0x58]);
}

#[cfg(test)]
mod tests {
    use super::super::code::JUMP_LEN;
    use super::*;

    #[test]
    fn the_present_way_is_the_replaced_code_and_the_missing_way_counts() {
        let replaced = [0x8A, 0x80, 0x5D, 0x0E, 0, 0];
        let checked = Checked {
            first: &[],
            test: &TEST_RAX,
            then: &replaced,
            missing: &[],
        };
        let code = stub(&checked, 0x1111, 0x2222, 0x3333);
        assert_eq!(code[..3], TEST_RAX);
        assert_eq!(code[3], ZERO);
        assert_eq!(usize::from(code[4]), replaced.len() + JUMP_LEN);
        assert_eq!(code[5..11], replaced);
        assert_eq!(code[11..11 + JUMP_LEN], jump(0x1111));
        assert!(code.ends_with(&jump(0x2222)));
        assert!(
            code.windows(8)
                .any(|bytes| bytes == 0x3333_u64.to_le_bytes())
        );
        let uncounted = stub(&checked, 0x1111, 0x2222, 0);
        assert_eq!(uncounted.len(), 11 + 2 * JUMP_LEN);
    }
}
