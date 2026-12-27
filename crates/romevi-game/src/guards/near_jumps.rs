// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`place.rs`,
// `patch.rs`, `near_calls.rs`).

//! A guard over fewer bytes than our absolute jump takes ([`JUMP_LEN`]): the first five of them
//! become a `jmp rel32` to a stub placed within reach below the image (as `near_calls` places
//! its stubs), and the rest of the replaced instructions become `nop`. The stub runs what it
//! replaced, or takes the function's own way out, and jumps on with an absolute jump, so only the
//! way in has to be near.
//!
//! The rules are those of every guard: it goes in only over the exact bytes this build has there
//! (and the bytes elsewhere its stub relies on), with every other thread stopped and none inside
//! the bytes (`patch`). A site that holds a near jump to a copy of its stub is in from an earlier
//! load and is left as it is; any other jump there is another hook's, and nothing is written.
//!
//! What no byte check can see is a branch from elsewhere into the middle of the replaced bytes:
//! each guard's file says what is known of that at its site.

use super::code::JUMP_LEN;
use super::near_calls::place_near;
use super::patch::Read;
use super::place::{self, ANOTHER_HOOK, NOT_EXPECTED, NOT_READABLE, Outcome};
use super::sites::Site;

/// `jmp rel32`'s opcode, and the bytes of the whole instruction.
pub(crate) const JUMP_NEAR: u8 = 0xE9;
pub(crate) const NEAR_JUMP_LEN: usize = 5;
/// `nop`: what fills the replaced bytes after the jump.
const NOP: u8 = 0x90;
/// The first byte of our absolute jump (`jmp [rip+0]`), which another guard of ours could have
/// put there.
const ABSOLUTE_JUMP_OPCODE: u8 = 0xFF;

/// Why the context check refused, in the words the other guards use.
const AROUND: &str = "the code around it is not as expected";

/// `jmp rel32` at `at` to `target`; none when it is out of a near jump's reach.
pub(crate) fn near_jump(at: usize, target: usize) -> Option<[u8; NEAR_JUMP_LEN]> {
    let relative = i32::try_from(target as i64 - (at + NEAR_JUMP_LEN) as i64).ok()?;
    let mut bytes = [JUMP_NEAR; NEAR_JUMP_LEN];
    bytes[1..].copy_from_slice(&relative.to_le_bytes());
    Some(bytes)
}

/// Where the `jmp rel32` at the start of `bytes`, at `at`, goes; none when it is no such jump.
pub(crate) fn jump_target(at: usize, bytes: &[u8]) -> Option<usize> {
    if bytes.len() < NEAR_JUMP_LEN || bytes[0] != JUMP_NEAR {
        return None;
    }
    let relative = i32::from_le_bytes(bytes[1..NEAR_JUMP_LEN].try_into().expect("four bytes"));
    Some(((at + NEAR_JUMP_LEN) as i64 + i64::from(relative)) as usize)
}

/// The bytes that go over `len` bytes at `at`: the jump to `stub_at`, then `nop`s.
pub(crate) fn over(at: usize, len: usize, stub_at: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![NOP; len.max(NEAR_JUMP_LEN)];
    bytes[..NEAR_JUMP_LEN].copy_from_slice(&near_jump(at, stub_at)?);
    Some(bytes)
}

/// A guard put in by a near jump over the whole instructions `expect` at `at` (five bytes at
/// least, fewer than our absolute jump takes).
pub(crate) fn site(name: &'static str, at: usize, expect: &[u8], stub: Vec<u8>) -> Site {
    debug_assert!((NEAR_JUMP_LEN..JUMP_LEN).contains(&expect.len()));
    Site {
        name,
        at,
        expect: expect.to_vec(),
        len: expect.len(),
        stub,
        context: Vec::new(),
    }
}

/// The bytes at `at` (relative to `base`) that a guard's stub relies on, which must be this
/// build's too.
pub(crate) trait Around {
    fn around(self, base: usize, at: usize, bytes: &[u8]) -> Self;
}

impl Around for Site {
    fn around(mut self, base: usize, at: usize, bytes: &[u8]) -> Self {
        self.context.push((base + at, bytes.to_vec()));
        self
    }
}

/// What a site is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Found {
    /// This build's bytes.
    Original,
    /// A near jump to a copy of the stub, the rest `nop`: in from an earlier load.
    Guarded,
    /// Neither: left as it is, and why.
    Refused(super::patch::Refused),
}

/// What the `site.len` bytes at `site.at` are: this build's, or our jump to a copy of its stub.
pub(crate) fn found(read: Read<'_>, site: &Site) -> Found {
    let now = place::code(read, site.at, site.len);
    if now.is_empty() {
        return Found::Refused(NOT_READABLE);
    }
    if now[..site.expect.len()] == *site.expect {
        return Found::Original;
    }
    if let Some(goes_to) = jump_target(site.at, &now) {
        let rest_nop = now[NEAR_JUMP_LEN..].iter().all(|&byte| byte == NOP);
        return if rest_nop && place::code(read, goes_to, site.stub.len()) == site.stub {
            Found::Guarded
        } else {
            Found::Refused(ANOTHER_HOOK)
        };
    }
    if now[0] == ABSOLUTE_JUMP_OPCODE {
        return Found::Refused(ANOTHER_HOOK);
    }
    Found::Refused(NOT_EXPECTED)
}

/// Puts `site` in by a near jump to its stub, placed within reach below `near` (the image's
/// base): when the bytes it relies on are this build's and the site is this build's or ours.
pub(crate) fn install(read: Read<'_>, near: usize, site: &Site) -> Outcome {
    let around = site
        .context
        .iter()
        .all(|(at, bytes)| place::code(read, *at, bytes.len()) == *bytes);
    if !around {
        return Outcome::Skipped(AROUND);
    }
    match found(read, site) {
        Found::Guarded => Outcome::AlreadyIn,
        Found::Refused(why) => Outcome::Skipped(why),
        Found::Original => write(read, near, site),
    }
}

/// The stub placed, and the jump to it written over this build's bytes.
fn write(read: Read<'_>, near: usize, site: &Site) -> Outcome {
    let now = place::code(read, site.at, site.len);
    let placed = match place_near(&site.stub, near) {
        Ok(placed) => placed,
        Err(why) => return Outcome::Skipped(why),
    };
    // From here on the stub lives for the process, even on error: a jump may lead to it.
    let Some(bytes) = over(site.at, site.len, placed) else {
        return Outcome::Skipped("the stub is out of the jump's reach");
    };
    // SAFETY: `len` bytes of the title's code, this build's (checked above, rechecked with every
    // other thread stopped and none inside them); the jump leads to a stub that runs what it
    // replaces or leaves by the function's own way out.
    match unsafe { super::patch::replace(site.at as *mut u8, &now, &bytes, read) } {
        Ok(()) => Outcome::In,
        Err(why) => Outcome::Skipped(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the made-up code is.
    const CODE_AT: usize = 0x1000;
    /// Where the made-up stub's copy is.
    const STUB_AT: usize = 0x1800;

    fn site(expect: &[u8], stub: &[u8]) -> Site {
        Site {
            name: "test",
            at: CODE_AT,
            expect: expect.to_vec(),
            len: expect.len(),
            stub: stub.to_vec(),
            context: vec![(CODE_AT + 0x100, vec![0xC3])],
        }
    }

    /// Memory of `code` at [`CODE_AT`] (with a `ret` at `+0x100`) and `stub` at [`STUB_AT`].
    fn memory(code: &[u8], stub: &[u8]) -> impl Fn(usize, &mut [u8]) -> bool {
        let mut bytes = vec![0xCC_u8; 0x1000];
        bytes[..code.len()].copy_from_slice(code);
        bytes[0x100] = 0xC3;
        bytes[STUB_AT - CODE_AT..STUB_AT - CODE_AT + stub.len()].copy_from_slice(stub);
        move |at: usize, out: &mut [u8]| {
            let Some(from) = at.checked_sub(CODE_AT) else {
                return false;
            };
            let Some(there) = bytes.get(from..from + out.len()) else {
                return false;
            };
            out.copy_from_slice(there);
            true
        }
    }

    #[test]
    fn a_near_jump_counts_from_its_end_and_is_read_back() {
        assert_eq!(near_jump(0x100, 0x105), Some([JUMP_NEAR, 0, 0, 0, 0]));
        let back = near_jump(0x100, 0x104).unwrap();
        assert_eq!(back, [JUMP_NEAR, 0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(jump_target(0x100, &back), Some(0x104));
        let far = 0x1_4000_0000;
        let below = far - super::super::near_calls::STUB_REACH;
        assert_eq!(
            jump_target(far, &near_jump(far, below).unwrap()),
            Some(below)
        );
        assert_eq!(near_jump(0, 0x1_0000_0000), None, "out of reach");
        assert_eq!(jump_target(0, &[0xE8, 0, 0, 0, 0]), None);
    }

    #[test]
    fn the_rest_of_the_replaced_bytes_is_nop() {
        let bytes = over(0x100, 8, 0x200).unwrap();
        assert_eq!(bytes[..NEAR_JUMP_LEN], near_jump(0x100, 0x200).unwrap());
        assert_eq!(bytes[NEAR_JUMP_LEN..], [NOP; 3]);
        assert_eq!(
            over(0x100, NEAR_JUMP_LEN, 0x200).unwrap().len(),
            NEAR_JUMP_LEN
        );
    }

    #[test]
    fn this_builds_bytes_are_original_and_other_bytes_refused() {
        let expect = [0x48, 0x8B, 0x80, 0x50, 0x06, 0, 0];
        let stub = [0x31, 0xC0, 0xC3];
        let this = site(&expect, &stub);
        assert_eq!(found(&memory(&expect, &stub), &this), Found::Original);
        let other = [0x48, 0x8B, 0x80, 0x58, 0x06, 0, 0];
        assert_eq!(
            found(&memory(&other, &stub), &this),
            Found::Refused(NOT_EXPECTED)
        );
        let mut unreadable = this;
        unreadable.at = 0x9000;
        assert_eq!(
            found(&memory(&expect, &stub), &unreadable),
            Found::Refused(NOT_READABLE)
        );
    }

    #[test]
    fn our_jump_from_an_earlier_load_is_in_and_another_jump_is_another_hook() {
        let expect = [0x48, 0x8B, 0x80, 0x50, 0x06, 0, 0];
        let stub = [0x31, 0xC0, 0xC3];
        let this = site(&expect, &stub);
        let ours = over(CODE_AT, expect.len(), STUB_AT).unwrap();
        assert_eq!(found(&memory(&ours, &stub), &this), Found::Guarded);
        let elsewhere = over(CODE_AT, expect.len(), STUB_AT + 0x10).unwrap();
        assert_eq!(
            found(&memory(&elsewhere, &stub), &this),
            Found::Refused(ANOTHER_HOOK)
        );
        let mut not_nop = ours.clone();
        not_nop[NEAR_JUMP_LEN] = 0xCC;
        assert_eq!(
            found(&memory(&not_nop, &stub), &this),
            Found::Refused(ANOTHER_HOOK)
        );
        let absolute = [0xFF, 0x25, 0, 0, 0, 0, 0];
        assert_eq!(
            found(&memory(&absolute, &stub), &this),
            Found::Refused(ANOTHER_HOOK)
        );
    }

    #[test]
    fn a_site_whose_own_bytes_are_a_near_jump_is_original_while_it_goes_where_this_build_goes() {
        // The site is itself a `jmp rel32` whose target the guard changes.
        let expect = near_jump(CODE_AT, CODE_AT + 0x100).unwrap();
        let stub = [0x31, 0xC0, 0xC3];
        let this = site(&expect, &stub);
        assert_eq!(found(&memory(&expect, &stub), &this), Found::Original);
        let ours = near_jump(CODE_AT, STUB_AT).unwrap();
        assert_eq!(found(&memory(&ours, &stub), &this), Found::Guarded);
    }

    #[test]
    fn other_bytes_around_the_site_keep_the_guard_out() {
        let expect = [0x48, 0x8B, 0x80, 0x50, 0x06, 0, 0];
        let mut this = site(&expect, &[0xC3]);
        this.context = vec![(CODE_AT + 0x100, vec![0x90])];
        let read = memory(&expect, &[0xC3]);
        assert_eq!(install(&read, CODE_AT, &this), Outcome::Skipped(AROUND));
        assert_eq!(
            install(
                &memory(&over(CODE_AT, 7, STUB_AT).unwrap(), &[0xC3]),
                CODE_AT,
                &site(&expect, &[0xC3])
            ),
            Outcome::AlreadyIn
        );
    }
}
