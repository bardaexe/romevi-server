// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`); uses the
// ported code pieces of `code.rs`.

//! A queued job that makes an object from an entity (`+0x38972B0`) and then copies one of the
//! entity's components to the new object. It looks the component up (`+0x4F56F90`, which takes
//! a component list in `rcx` and answers the component or 0) in the entity's list, then in the
//! new object's (`[new object + 0x28]`), and gives the two to the copy (`+0xF7F7D0`: the target
//! in `rcx`, the source in `rdx`). A new object can have no list yet: the lookup reads through
//! the missing list and the game ends (seen at `+0x50705D0`, reading `0x28`, with many shared
//! cars made and removed quickly). The copy checks its source, not its target.
//!
//! The guard changes where the job's second lookup call and its copy call go
//! (`near_calls`): to stubs that answer 0 without calling on when `rcx` is null, a lookup
//! without a list finding nothing and a copy without a target doing nothing, and otherwise jump
//! on to the game's function. Everything else runs as before. The copy's guard goes in first,
//! as the lookup's "nothing" must not reach an unguarded copy.
//!
//! The calls are known from their targets; the instructions around them that set `rcx` and
//! `rdx` (from notes on this build, still to be confirmed in the game) must be this build's
//! too, or the guard is left out. Whether it keeps the game running there can only be seen in
//! the game.

use super::code::{jump, jump_from, land};
use super::near_calls::{self, CALL_LEN, Found, near_call};
use super::patch::Read;
use super::place::{self, Outcome};

/// Where the game faulted before the guard: in what the lookup calls, reading the missing list.
pub(crate) const FAULT: usize = 0x507_05D0;
/// The component lookup: the list in `rcx`, the component or 0 in `rax`.
pub(crate) const LOOKUP: usize = 0x4F5_6F90;
/// The component copy: the target in `rcx`, the source in `rdx`.
pub(crate) const COPY: usize = 0xF7_F7D0;

/// The lookup's call for the new object's list.
pub(crate) const LOOKUP_CALL_AT: usize = 0x389_746D;
/// The copy's call.
pub(crate) const COPY_CALL_AT: usize = 0x389_7478;
/// The bytes before the lookup's call: `mov rax,[rsi+0x60]; mov rcx,[rax+0x28]; call` the
/// lookup (the entity's component); `mov rcx,[rdi+0x28]` (the new object's list); `mov rsi,rax`.
pub(crate) const BEFORE_AT: usize = 0x389_7459;

/// `mov rcx,rax; mov rdx,rsi`, between the two calls: the lookup's answer as the copy's target,
/// the entity's component as its source.
const COPY_ARGUMENTS: [u8; 6] = [0x48, 0x89, 0xC1, 0x48, 0x89, 0xF2];
/// `mov rax,[rsi+0x60]; mov rcx,[rax+0x28]`.
const ENTITY_LIST: [u8; 8] = [0x48, 0x8B, 0x46, 0x60, 0x48, 0x8B, 0x48, 0x28];
/// `mov rcx,[rdi+0x28]; mov rsi,rax`.
const NEW_LIST: [u8; 7] = [0x48, 0x8B, 0x4F, 0x28, 0x48, 0x89, 0xC6];
/// `test rcx,rcx`.
const TEST_RCX: [u8; 3] = [0x48, 0x85, 0xC9];
/// `jz` (short form).
const ZERO: u8 = 0x74;
/// `xor eax,eax; ret`: the answer of what was left out.
const NOTHING: [u8; 3] = [0x31, 0xC0, 0xC3];

/// The instructions around the two calls: where they are (offsets from the image base), and
/// their bytes.
pub(crate) fn around() -> [(usize, Vec<u8>); 2] {
    let first_call = BEFORE_AT + ENTITY_LIST.len();
    let first = near_call(first_call, LOOKUP).expect("within the image");
    let before = [&ENTITY_LIST[..], &first, &NEW_LIST].concat();
    [
        (BEFORE_AT, before),
        (LOOKUP_CALL_AT + CALL_LEN, COPY_ARGUMENTS.to_vec()),
    ]
}

/// A stub in place of a call to `function`: with `rcx` null it answers 0, otherwise it goes on
/// to `function` (which returns to the call's caller).
pub(crate) fn only_with_rcx(function: usize) -> Vec<u8> {
    let mut code = TEST_RCX.to_vec();
    let missing = jump_from(&mut code, ZERO);
    code.extend_from_slice(&jump(function));
    land(&mut code, missing);
    code.extend_from_slice(&NOTHING);
    code
}

/// Puts the guard in for the title at `base`: the copy's call first, then the lookup's.
pub(crate) fn install(base: usize, read: Read<'_>) -> Outcome {
    let holds = around()
        .iter()
        .all(|(at, bytes)| place::code(read, base + at, bytes.len()) == *bytes);
    if !holds {
        return Outcome::Skipped("the code around it is not as expected");
    }
    let copy = (base + COPY_CALL_AT, base + COPY, only_with_rcx(base + COPY));
    let lookup = (
        base + LOOKUP_CALL_AT,
        base + LOOKUP,
        only_with_rcx(base + LOOKUP),
    );
    let mut outcome = Outcome::AlreadyIn;
    for (at, target, stub) in [copy, lookup] {
        let put = match near_calls::found(read, at, target, &stub) {
            Found::Guarded => continue,
            Found::Refused(why) => Outcome::Skipped(why),
            Found::Original => match near_calls::place_near(&stub, base) {
                Ok(placed) => near_calls::redirect(read, at, placed),
                Err(why) => Outcome::Skipped(why),
            },
        };
        if put != Outcome::In {
            return put;
        }
        outcome = Outcome::In;
    }
    outcome
}

/// What the attach is told of the guard when the copy's call is not this build's.
#[cfg(test)]
pub(crate) const REFUSED: Outcome = Outcome::Skipped(place::NOT_EXPECTED);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calls_lead_where_the_job_goes() {
        let [(before_at, before), (between_at, between)] = around();
        assert_eq!(before_at + before.len(), LOOKUP_CALL_AT);
        assert_eq!(between_at + between.len(), COPY_CALL_AT);
        let first_call = BEFORE_AT + ENTITY_LIST.len();
        assert_eq!(
            near_calls::call_target(first_call, &before[ENTITY_LIST.len()..]),
            Some(LOOKUP)
        );
    }

    /// The title as memory: the code around the calls as this build has it, the two calls to
    /// `lookup` and `copy`.
    fn title(lookup: usize, copy: usize) -> impl Fn(usize, &mut [u8]) -> bool {
        let mut code = [0xCC_u8; 0x40];
        let start = BEFORE_AT;
        for (at, bytes) in around() {
            code[at - start..at - start + bytes.len()].copy_from_slice(&bytes);
        }
        let mut call = |at: usize, target: usize| {
            let bytes = near_call(at, target).unwrap();
            code[at - start..at - start + CALL_LEN].copy_from_slice(&bytes);
        };
        call(LOOKUP_CALL_AT, lookup);
        call(COPY_CALL_AT, copy);
        move |at: usize, out: &mut [u8]| {
            let Some(bytes) = at
                .checked_sub(start)
                .and_then(|from| code.get(from..from + out.len()))
            else {
                return false;
            };
            out.copy_from_slice(bytes);
            true
        }
    }

    #[test]
    fn another_build_or_hook_gets_no_guard() {
        // At base 0, as the offsets are; another target for the copy's call.
        let read = title(LOOKUP, COPY + 1);
        assert_eq!(install(0, &read), REFUSED);
        let shifted = title(LOOKUP, COPY);
        assert_eq!(
            install(1, &shifted),
            Outcome::Skipped("the code around it is not as expected")
        );
    }

    #[test]
    fn the_stub_tests_rcx_before_it_goes_on() {
        let stub = only_with_rcx(0x1234);
        assert_eq!(stub[..3], TEST_RCX);
        assert_eq!(stub[3], ZERO);
        assert_eq!(usize::from(stub[4]), super::super::code::JUMP_LEN);
        assert_eq!(stub[stub.len() - NOTHING.len()..], NOTHING);
    }
}
