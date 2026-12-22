// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 0f6b34fe (its pull
// request 1568, carrying TideOPL's guards of its pull request 945):
// `mods/sixm/src/native_guards.rs` (`body_link`, `target`, `bone_target`, `submit`, their
// constants and tests). Changed by the ROME VI contributors, 2026: the stubs count nothing (the
// framework logs which guards went in, not how often they took over), and the bytes of each way
// out are checked by the installer's list (`sites.rs`).

//! Guards for links the game reads again after it checked them once: a body's physics link, an
//! entity's target, a bone target's entity and link, and a scene list's processor. Each
//! function has its own way for a missing link; by the second read the link can be gone (a car
//! or person removed, a copy retired), and each guard takes that way instead of reading 0.
//! Position independent; the ways out belong to the original functions.

use super::code::{call, conditional, jump, near_target};

/// A body's physics step (sub at title+4E277C0, a game worker) reads its object's link at +20h,
/// finds one, and later reads it again while another thread may clear it: a read of 310h at
/// title+4E28686 (2026-12-19, about 20 ms after a person was moved out of a moving car).
pub(super) const BODY_LINK_AT: usize = 0x4E2_864F;
pub(super) const BODY_LINK_BYTES: [u8; 16] = [
    0x48, 0x8B, 0x49, 0x20, // mov rcx,[rcx+20h]
    0x0F, 0xB6, 0x90, 0x8C, 3, 0, 0, // movzx edx,byte [rax+38Ch]
    0xC4, 0x41, 0x30, 0x57, 0xC9, // vxorps xmm9,xmm9,xmm9
];
/// The step's own way for a body without a link (where it goes when what the link leads to is
/// missing); it needs RCX = the object, as at [`BODY_LINK_AT`].
pub(super) const BODY_LINK_NONE: usize = 0x4E2_7FBC;
/// `mov rbx,[rcx+20h]; test rbx,rbx`.
pub(super) const BODY_LINK_NONE_BYTES: [u8; 7] = [0x48, 0x8B, 0x59, 0x20, 0x48, 0x85, 0xDB];

/// [`BODY_LINK_AT`]: the link read once; none, the way without one.
pub(super) fn body_link(resume: usize, none: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x8B, 0x51, 0x20, 0x48, 0x85, 0xD2]; // mov rdx,[rcx+20h]; test rdx,rdx
    let gone = conditional(&mut code, 0x84);
    code.extend_from_slice(&[0x48, 0x89, 0xD1]); // mov rcx,rdx
    code.extend_from_slice(&BODY_LINK_BYTES[4..]);
    code.extend_from_slice(&jump(resume));
    let skip = code.len();
    near_target(&mut code, gone, skip);
    code.extend_from_slice(&jump(none));
    code
}

/// A yes/no check on an entity's target (sub at title+574D80) resolves the handle at +688h and
/// reads the result without looking: a read of 9Ch at title+574D9A when the target is gone
/// (2026-12-19, as a car's copy was taken over). Both callers check that handle first; this one
/// finds it gone in between. The guard answers 1: the answer its wrapper (title+3CADFD1) gives a
/// gone target, and the way its other caller (title+574937) leaves at once.
pub(super) const TARGET_AT: usize = 0x57_4D8B;
pub(super) const TARGET_BYTES: [u8; 15] = [
    0x48, 0x89, 0xCE, // mov rsi,rcx
    0x48, 0x8B, 0x89, 0x88, 6, 0, 0, // mov rcx,[rcx+688h]
    0xE8, 0x16, 0xD4, 0xA8, 4, // call title+50021B0
];
/// The handle's resolver [`TARGET_BYTES`] calls.
pub(super) const TARGET_RESOLVE: usize = 0x500_21B0;
/// The check's end once its answer is in AL.
pub(super) const TARGET_OUT: usize = 0x57_4DB2;
/// `vmovaps xmm6,[rsp+40h]; add rsp,50h; pop rsi; ret`.
pub(super) const TARGET_OUT_BYTES: [u8; 12] = [
    0xC5, 0xF8, 0x28, 0x74, 0x24, 0x40, 0x48, 0x83, 0xC4, 0x50, 0x5E, 0xC3,
];

/// [`TARGET_AT`]: nothing resolved answers 1.
pub(super) fn target(resume: usize, out: usize, resolve: usize) -> Vec<u8> {
    let mut code = TARGET_BYTES[..10].to_vec();
    code.extend_from_slice(&call(resolve));
    code.extend_from_slice(&[0x48, 0x85, 0xC0]); // test rax,rax
    let gone = conditional(&mut code, 0x84);
    code.extend_from_slice(&jump(resume));
    let skip = code.len();
    near_target(&mut code, gone, skip);
    code.extend_from_slice(&[0xB0, 1]); // mov al,1
    code.extend_from_slice(&jump(out));
    code
}

/// A task's target point on a bone of another entity (sub at title+435D5C0, on a worker,
/// 2026-12-20): the target's handle indexes the entity table with no check, and the entity's
/// link at +20h goes unchecked to title+5022FB0, which reads `[link+528h]` (title+167D27). The
/// same function tests that link itself a little later (title+435D853). Seen with a copy whose
/// person was just retired while police aimed at it.
pub(super) const BONE_TARGET_AT: usize = 0x435_D613;
pub(super) const BONE_TARGET_BYTES: [u8; 22] = [
    0x0F, 0xB7, 0xCA, // movzx ecx,dx
    0xC1, 0xE1, 0x04, // shl ecx,4
    0x48, 0x8B, 0x04, 0x08, // mov rax,[rax+rcx]
    0x48, 0x8B, 0x58, 0x20, // mov rbx,[rax+20h]
    0x48, 0x89, 0xD9, // mov rcx,rbx
    0xE8, 0x87, 0x59, 0xCC, 0x00, // call title+5022FB0
];
/// The bone lookup [`BONE_TARGET_BYTES`] calls.
pub(super) const BONE_TARGET_LOOKUP: usize = 0x502_2FB0;
/// The function's own way for a target with nothing to add (taken just after the lookup when
/// it answers 0): it writes only its own frame and returns.
pub(super) const BONE_TARGET_NONE: usize = 0x435_D7BB;
/// `mov qword [rsp+20h],0`: the start of that way.
pub(super) const BONE_TARGET_NONE_BYTES: [u8; 9] = [0x48, 0xC7, 0x44, 0x24, 0x20, 0, 0, 0, 0];

/// [`BONE_TARGET_AT`]: no entity or no link adds nothing.
pub(super) fn bone_target(resume: usize, none: usize, lookup: usize) -> Vec<u8> {
    let mut code = BONE_TARGET_BYTES[..10].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xC0]); // test rax,rax
    let no_entity = conditional(&mut code, 0x84);
    code.extend_from_slice(&BONE_TARGET_BYTES[10..14]);
    code.extend_from_slice(&[0x48, 0x85, 0xDB]); // test rbx,rbx
    let no_link = conditional(&mut code, 0x84);
    code.extend_from_slice(&BONE_TARGET_BYTES[14..17]);
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&jump(resume));
    let skip = code.len();
    near_target(&mut code, no_entity, skip);
    near_target(&mut code, no_link, skip);
    code.extend_from_slice(&jump(none));
    code
}

/// A worker that hands one item of a scene list to the list's processor (sub at title+C471F0)
/// builds the item's record on its stack, then calls the processor the list keeps at +18h
/// without looking: a read of 0 at title+C473E5. Seen right after a player's copy was taken
/// away after a fight (2026-12-14, twice) and again on 2026-12-21.
pub(super) const SUBMIT_AT: usize = 0xC4_73D9;
/// `mov rcx,[rsi+18h]; lea rdx,[rsp+20h]; mov r8,rdi; mov rax,[rcx]`.
pub(super) const SUBMIT_BYTES: [u8; 15] = [
    0x48, 0x8B, 0x4E, 0x18, 0x48, 0x8D, 0x54, 0x24, 0x20, 0x49, 0x89, 0xF8, 0x48, 0x8B, 0x01,
];
/// The worker's own way for an item that gave no record (where it goes when the processor
/// answers -1): it frees the record's memory and returns.
pub(super) const SUBMIT_NONE: usize = 0xC4_7409;
/// `mov [rsp+20h],r15; mov dword [rsp+64h],0`.
pub(super) const SUBMIT_NONE_BYTES: [u8; 13] = [
    0x4C, 0x89, 0x7C, 0x24, 0x20, 0xC7, 0x44, 0x24, 0x64, 0, 0, 0, 0,
];

/// [`SUBMIT_AT`]: no processor, no record.
pub(super) fn submit(resume: usize, none: usize) -> Vec<u8> {
    let mut code = SUBMIT_BYTES[..4].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx,rcx
    let gone = conditional(&mut code, 0x84);
    code.extend_from_slice(&SUBMIT_BYTES[4..]);
    code.extend_from_slice(&jump(resume));
    let skip = code.len();
    near_target(&mut code, gone, skip);
    code.extend_from_slice(&jump(none));
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address a `call rel32` ending at `end` goes to.
    fn called(end: usize, rel: &[u8]) -> usize {
        let rel = i32::from_le_bytes(rel.try_into().expect("four bytes")) as isize;
        (end as isize + rel) as usize
    }

    #[test]
    fn the_calls_the_guards_rebuild_go_where_the_titles_did() {
        let target_end = TARGET_AT + TARGET_BYTES.len();
        assert_eq!(called(target_end, &TARGET_BYTES[11..]), TARGET_RESOLVE);
        let bone_end = BONE_TARGET_AT + BONE_TARGET_BYTES.len();
        assert_eq!(
            called(bone_end, &BONE_TARGET_BYTES[18..]),
            BONE_TARGET_LOOKUP
        );
    }
}
