// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP: `mods/sixm/src/native_guards.rs`
// (`part_link`, `part_kind`, `part_near`, their constants and tests: commit 961e3dcc; `rank`,
// its constants and test: commit bcd2830b; `part_body`, its constants and test: commit
// b3d64bc3 of its pull request 1125; `car_record`, its constants and test: commit b9c248fb of
// its pull request 1597). Changed by the ROME VI contributors, 2026: the stubs
// count nothing (the framework logs which guards went in, not how often they took over), and
// the bytes of each way out are checked by the installer's list (`sites.rs`).

//! Guards for a vehicle part's update and for the frame's ranking of objects' parts. A part's
//! update (title+24F4B30) checks the entity linked at the part's +110h once, at its start, then
//! reads it again after virtual calls and helpers without looking; the link is cleared meanwhile
//! when that entity goes (a copy deleted, a person retired): reads at title+24F5759, 24F5438 and
//! 24F4FD5, the second commonest crash with five to seven players. The same update then calls
//! through the part's physics body without looking (title+24F53C3). Each guard takes the
//! update's own way for an entity that isn't there or isn't of that kind.
//! Position independent; the ways out belong to the original functions.

use super::code::{call, conditional, jump, near_target};

/// `mov r14,[rax+110h]; mov ecx,[r14+9Ch]`, then a `call` (title+24F5760).
pub(super) const LINK_AT: usize = 0x24F_5752;
pub(super) const LINK_BYTES: [u8; 14] = [
    0x4C, 0x8B, 0xB0, 0x10, 1, 0, 0, 0x41, 0x8B, 0x8E, 0x9C, 0, 0, 0,
];
/// Where the update goes for an entity not of kind 2: it doesn't read R14 again.
pub(super) const LINK_OTHER: usize = 0x24F_57A7;
/// `mov rcx,[rsp+40h]`.
pub(super) const LINK_OTHER_BYTES: [u8; 5] = [0x48, 0x8B, 0x4C, 0x24, 0x40];

/// `mov rcx,[rax+110h]; cmp byte [rcx+30h],2; jnz title+24F552F`.
pub(super) const KIND_AT: usize = 0x24F_5431;
pub(super) const KIND_BYTES: [u8; 17] = [
    0x48, 0x8B, 0x88, 0x10, 1, 0, 0, 0x80, 0x79, 0x30, 2, 0x0F, 0x85, 0xED, 0, 0, 0,
];
/// How many of [`KIND_BYTES`] come before the `jnz`: the link read and the kind's compare.
const KIND_COMPARE_END: usize = 11;
/// The `jnz`'s target, which needs RAX (the part) only.
pub(super) const KIND_OTHER: usize = 0x24F_552F;
/// `lea r14,[rsp+170h]`.
pub(super) const KIND_OTHER_BYTES: [u8; 8] = [0x4C, 0x8D, 0xB4, 0x24, 0x70, 1, 0, 0];

/// `mov ecx,[rbx+9Ch]; call title+50BB780; mov rdi,rax`, RBX being +110h read again at
/// title+24F4F38.
pub(super) const NEAR_AT: usize = 0x24F_4FD5;
pub(super) const NEAR_BYTES: [u8; 14] = [
    0x8B, 0x8B, 0x9C, 0, 0, 0, 0xE8, 0xA0, 0x67, 0xBC, 2, 0x48, 0x89, 0xC7,
];
/// How many of [`NEAR_BYTES`] come before the call: the handle's read.
const NEAR_READ_LEN: usize = 6;
/// Where [`NEAR_BYTES`]' call ends.
const NEAR_CALL_END: usize = 11;
/// The lookup [`NEAR_BYTES`] calls.
pub(super) const NEAR_LOOKUP: usize = 0x50B_B780;
/// Where the update goes when that lookup finds nothing: its end, which gives back its frame.
pub(super) const UPDATE_END: usize = 0x24F_58EE;
/// `vmovaps xmm6,[rsp+2E0h]`.
pub(super) const UPDATE_END_BYTES: [u8; 9] = [0xC5, 0xF8, 0x28, 0xB4, 0x24, 0xE0, 2, 0, 0];

/// The same update then looks up the part's physics body by its handle at +118h
/// (title+24F4FF1). A handle whose generation is no longer the slot's gives none, and the
/// update calls through it all the same: a read of 0 at title+24F53C3 (2026-12-21, two
/// players' cars bumping). No body takes the update's end ([`UPDATE_END`]), which it takes
/// itself a few reads earlier; between the two it only reads.
///
/// `mov rdx,[rax+118h]; mov rax,[rbx]; mov rcx,rbx; mov r8b,1`, RBX the body. Both ways out of
/// the lookup come here, at its first byte.
pub(super) const BODY_AT: usize = 0x24F_53BC;
pub(super) const BODY_BYTES: [u8; 16] = [
    0x48, 0x8B, 0x90, 0x18, 1, 0, 0, 0x48, 0x8B, 0x03, 0x48, 0x89, 0xD9, 0x41, 0xB0, 1,
];

/// Each frame the game ranks some parts of its objects (up to 16 an object) in a list it makes
/// on the stack (title+388B570), as long as a count taken earlier in the frame. That count
/// leaves out objects the ranking still takes, and the ranking adds parts without looking at the
/// room: the list runs over the function's own saved values just above it (a wild read at
/// title+388B7C5 with two and five players; more parts too many write over saved registers and
/// the return address). A part with no room left isn't ranked this frame.
///
/// `movzx edx,byte [r14+rcx+30h]; vcvtsi2ss xmm0,xmm2,edx; movsxd rdx,r13d; inc r13d`: a part
/// is added as entry R13.
pub(super) const RANK_AT: usize = 0x388_B703;
pub(super) const RANK_BYTES: [u8; 16] = [
    0x41, 0x0F, 0xB6, 0x54, 0x0E, 0x30, 0xC5, 0xEA, 0x2A, 0xC2, 0x49, 0x63, 0xD5, 0x41, 0xFF, 0xC5,
];
/// `inc rcx; cmp rax,rcx; jnz`: on to the next part.
pub(super) const RANK_NEXT: usize = 0x388_B749;
pub(super) const RANK_NEXT_BYTES: [u8; 8] = [0x48, 0xFF, 0xC1, 0x48, 0x39, 0xC8, 0x75, 0x8B];
/// The frame (`sub rsp,48h; lea rbp,[rsp+40h]`): RBP-40h is where the list ends.
pub(super) const RANK_FRAME_AT: usize = 0x388_B57C;
pub(super) const RANK_FRAME_BYTES: [u8; 9] = [0x48, 0x83, 0xEC, 0x48, 0x48, 0x8D, 0x6C, 0x24, 0x40];
/// The list (`sub rsp,rax; mov rdi,rsp; mov [rbp-38h],r15`): RDI is where it starts.
pub(super) const RANK_LIST_AT: usize = 0x388_B5D1;
pub(super) const RANK_LIST_BYTES: [u8; 10] =
    [0x48, 0x29, 0xC4, 0x48, 0x89, 0xE7, 0x4C, 0x89, 0x7D, 0xC8];

/// A vehicle's per-frame update (title+4FE0DB0) calls title+4FE15B0, which looks up two of the
/// vehicle's records by its handle and goes on without the first only, so it takes the second for
/// granted: with neither (the handle's slots gone while the update still holds the vehicle), R14
/// is 0 and `cmp dword [r14+258h],0` reads 258h (title+4FE1A18, most crash reports of a race
/// server's build). No record takes the function's own way for a record with no entries.
///
/// `cmp dword [r14+258h],0; jz title+4FE1AB0`.
pub(super) const RECORD_AT: usize = 0x4FE_1A18;
pub(super) const RECORD_BYTES: [u8; 14] = [
    0x41, 0x83, 0xBE, 0x58, 2, 0, 0, 0, 0x0F, 0x84, 0x8A, 0, 0, 0,
];
/// How many of [`RECORD_BYTES`] come before the `jz`: the entries' compare.
const RECORD_COMPARE_END: usize = 8;
/// The `jz`'s target, the function's end: `vxorps xmm0,xmm0,xmm0; vmovaps xmm6,[rsp+230h]`.
pub(super) const RECORD_EMPTY: usize = 0x4FE_1AB0;
pub(super) const RECORD_EMPTY_BYTES: [u8; 13] = [
    0xC5, 0xF8, 0x57, 0xC0, 0xC5, 0xF8, 0x28, 0xB4, 0x24, 0x30, 2, 0, 0,
];

/// [`RECORD_AT`]: no record is as a record with no entries.
pub(super) fn record(resume: usize, empty: usize) -> Vec<u8> {
    let mut code = vec![0x4D, 0x85, 0xF6]; // test r14,r14
    let gone = conditional(&mut code, 0x84);
    code.extend_from_slice(&RECORD_BYTES[..RECORD_COMPARE_END]);
    let none = conditional(&mut code, 0x84);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, gone, out);
    near_target(&mut code, none, out);
    code.extend_from_slice(&jump(empty));
    code
}

/// [`LINK_AT`]: no entity takes the way for another kind.
pub(super) fn link(resume: usize, other: usize) -> Vec<u8> {
    let mut code = LINK_BYTES[..7].to_vec();
    code.extend_from_slice(&[0x4D, 0x85, 0xF6]); // test r14,r14
    let none = conditional(&mut code, 0x84);
    code.extend_from_slice(&LINK_BYTES[7..]);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, none, out);
    code.extend_from_slice(&jump(other));
    code
}

/// [`KIND_AT`]: no entity is as one of another kind.
pub(super) fn kind(resume: usize, other: usize) -> Vec<u8> {
    let mut code = KIND_BYTES[..7].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx,rcx
    let none = conditional(&mut code, 0x84);
    code.extend_from_slice(&KIND_BYTES[7..KIND_COMPARE_END]);
    let unlike = conditional(&mut code, 0x85);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, none, out);
    near_target(&mut code, unlike, out);
    code.extend_from_slice(&jump(other));
    code
}

/// [`NEAR_AT`]: no entity is as nothing found by the lookup.
pub(super) fn near(resume: usize, none: usize, lookup: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x85, 0xDB]; // test rbx,rbx
    let gone = conditional(&mut code, 0x84);
    code.extend_from_slice(&NEAR_BYTES[..NEAR_READ_LEN]);
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&NEAR_BYTES[NEAR_CALL_END..]);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, gone, out);
    // What the lookup's empty answer leaves: RDI none, RAX the part.
    code.extend_from_slice(&[0x31, 0xFF, 0x48, 0x8B, 0x44, 0x24, 0x40]); // xor edi,edi; mov rax,[rsp+40h]
    code.extend_from_slice(&jump(none));
    code
}

/// [`BODY_AT`]: no body ends the update.
pub(super) fn body(resume: usize, none: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x85, 0xDB]; // test rbx,rbx
    let gone = conditional(&mut code, 0x84);
    code.extend_from_slice(&BODY_BYTES);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, gone, out);
    code.extend_from_slice(&jump(none));
    code
}

/// [`RANK_AT`]: with the list full (R13 at its room, (RBP-40h-RDI)/16), the part goes to
/// `next`. RDX, which the title sets at once, holds the room meanwhile.
pub(super) fn rank(resume: usize, next: usize) -> Vec<u8> {
    let mut code = vec![
        0x48, 0x8D, 0x55, 0xC0, // lea rdx,[rbp-40h]
        0x48, 0x29, 0xFA, // sub rdx,rdi
        0x48, 0xC1, 0xEA, 0x04, // shr rdx,4: an entry is 16 bytes
        0x41, 0x39, 0xD5, // cmp r13d,edx
    ];
    let full = conditional(&mut code, 0x83); // jae
    code.extend_from_slice(&RANK_BYTES);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, full, out);
    code.extend_from_slice(&jump(next));
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address a `rel32` ending at `end` goes to.
    fn reached(end: usize, rel: &[u8]) -> usize {
        let rel = i32::from_le_bytes(rel.try_into().expect("four bytes")) as isize;
        (end as isize + rel) as usize
    }

    #[test]
    fn the_titles_branches_and_calls_go_where_the_guards_go() {
        let kind_end = KIND_AT + KIND_BYTES.len();
        assert_eq!(reached(kind_end, &KIND_BYTES[13..]), KIND_OTHER);
        let record_end = RECORD_AT + RECORD_BYTES.len();
        assert_eq!(reached(record_end, &RECORD_BYTES[10..]), RECORD_EMPTY);
        let near_call = NEAR_AT + NEAR_CALL_END;
        assert_eq!(
            reached(near_call, &NEAR_BYTES[NEAR_READ_LEN + 1..NEAR_CALL_END]),
            NEAR_LOOKUP
        );
    }

    #[test]
    fn every_site_has_room_for_its_jump() {
        use super::super::code::JUMP_LEN;
        for len in [
            LINK_BYTES.len(),
            KIND_BYTES.len(),
            NEAR_BYTES.len(),
            BODY_BYTES.len(),
            RANK_BYTES.len(),
            RECORD_BYTES.len(),
        ] {
            assert!(len >= JUMP_LEN);
        }
    }
}
