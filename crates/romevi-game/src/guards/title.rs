// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/crashfix.rs` (the first guards: the list walk, the part update and place, the
// empty getter, and the missing movement). Changed by the ROME VI contributors, 2026: the stubs
// are made by functions here instead of inline in the installer, the code is read with the
// reader the caller gives, and the seat walk's guard is left out (`romevi_game::repair` covers
// that fault).

//! The first guards for faults in the title itself, from crash reports of December 2026.
//!
//! The first: a per-frame walk of a list of entries re-reads an entry's pointer at +10h after
//! acting on it and reads through it even when it is gone (read of 0x28 at title+0x1EC8C3D;
//! seen twice in play with other players, 2026-12-08). The guard takes an entry without one
//! down the path the walk already has for a finished entry, which checks every pointer.
//!
//! Not taken: FasterMP's guard over `GET_CLOSEST_VEHICLE`'s seat walk (title+0x4AAD563), which
//! skips the walk for every vehicle. ROME VI's repair of the same fault
//! (`crate::image::repair`) keeps the walk and only gives a vehicle with no seat component a
//! blank one, so the filter still judges the seats of every other vehicle.

use super::code::jump;

/// `mov rax,[rdi+10h]; mov r12,0FFFFFFFF00000000h; cmp byte [rax+28h],0; js`
pub(super) const AT: usize = 0x1EC_8C2F;
pub(super) const EXPECT: [u8; 20] = [
    0x48, 0x8B, 0x47, 0x10, 0x49, 0xBC, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0x80, 0x78, 0x28, 0x00,
    0x0F, 0x88,
];
/// The bytes replaced: those four instructions.
pub(super) const LEN: usize = 24;
/// Where the walk lets an entry go, and where it moves to the next one.
pub(super) const FINISHED: usize = 0x1EC_8C47;
pub(super) const NEXT: usize = 0x1EC_8D53;

/// The list walk's stub: the entry's pointer looked at before it is read through.
pub(super) fn walk(finished: usize, next: usize) -> Vec<u8> {
    let mut entry = vec![
        0x49, 0xBC, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, // mov r12, 0FFFFFFFF00000000h
        0x48, 0x8B, 0x47, 0x10, // mov rax, [rdi+10h]
        0x48, 0x85, 0xC0, // test rax, rax
        0x74, 0x06, // jz finished
        0x80, 0x78, 0x28, 0x00, // cmp byte [rax+28h], 0
        0x78, 0x0E, // js next
    ];
    entry.extend_from_slice(&jump(finished));
    entry.extend_from_slice(&jump(next));
    entry
}

/// A per-part update (`push rsi; push rdi; sub rsp,78h`, two register
/// saves) that reads through the part's pointer at +1180h without looking:
/// a read of 0x64 at title+0x506E177 (2026-12-09, with another player).
pub(super) const PART_AT: usize = 0x506_E0A0;
pub(super) const PART_EXPECT: [u8; 18] = [
    0x56, 0x57, 0x48, 0x83, 0xEC, 0x78, 0xC5, 0xF8, 0x29, 0x7C, 0x24, 0x60, 0xC5, 0xF8, 0x29, 0x74,
    0x24, 0x50,
];

/// Another that reads through the same pointer at +1180h without looking
/// (`push r15; push r14; push rsi; push rdi; push rbp; push rbx; sub
/// rsp,0D8h`): a read of 0 at title+0x5CAEB72 (2026-12-09, many clones).
pub(super) const PLACE_AT: usize = 0x5CA_E950;
pub(super) const PLACE_EXPECT: [u8; 15] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xD8, 0x00, 0x00, 0x00,
];

/// A stub for a function at `at` that returns 0 when its part has no pointer
/// at +1180h, and else runs its first instructions (`head`) and goes on.
pub(super) fn guard_part(at: usize, head: &[u8]) -> Vec<u8> {
    let mut stub = vec![
        0x48, 0x83, 0xB9, 0x80, 0x11, 0x00, 0x00, 0x00, // cmp qword [rcx+1180h], 0
        0x75, 0x03, // jnz on
        0x31, 0xC0, // xor eax, eax
        0xC3, // ret
    ];
    stub.extend_from_slice(head);
    stub.extend_from_slice(&jump(at + head.len()));
    stub
}

/// A getter (`mov rax,[rcx+68h]; vmovss xmm0,[rax+40h]; ret`, then padding)
/// called with no object in a ped's update: a read of 0x68 at
/// title+0x4E3FA80, the commonest fault with other players' people about
/// (2026-12-09).
pub(super) const GET_AT: usize = 0x4E3_FA80;
pub(super) const GET_EXPECT: [u8; 16] = [
    0x48, 0x8B, 0x41, 0x68, 0xC5, 0xFA, 0x10, 0x40, 0x40, 0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC,
];

/// The getter's stub: 0.0 with no object or nothing at its +68h.
pub(super) fn getter() -> Vec<u8> {
    vec![
        0x48, 0x85, 0xC9, // test rcx, rcx
        0x74, 0x13, // jz none
        0x48, 0x8B, 0x41, 0x68, // mov rax, [rcx+68h]
        0x48, 0x85, 0xC0, // test rax, rax
        0x74, 0x0A, // jz none
        0xC5, 0xFA, 0x10, 0x40, 0x40, // vmovss xmm0, [rax+40h]
        0xC3, // ret
        0x90, 0x90, 0x90, 0x90, // (none is at +24)
        0xC5, 0xF8, 0x57, 0xC0, // vxorps xmm0, xmm0, xmm0
        0xC3, // ret
    ]
}

// #209: a type-4 task can outlive its movement. Reject that clone at
// dispatch, BEFORE allocating either object. The ordinary default returns
// no clone; never construct a partial one or overwrite its failure flag.
pub(super) const CLONE: usize = 0x19E_3406;
pub(super) const CLONE_HEAD: [u8; 18] = [
    0x8B, 0x81, 0x28, 1, 0, 0, 0x48, 0x89, 0xCE, // eax = kind; rsi = this
    0x83, 0xF8, 2, 0x0F, 0x85, 0xBA, 0, 0, 0, // cmp eax,2; jne dispatch
];
pub(super) const NO_CLONE: usize = 0x19E_34C3;
pub(super) const DISPATCH: usize = 0x19E_34D2;
/// The clone function's prologue, right before [`CLONE`]: `push rsi; push rdi; sub rsp,28h`.
const CLONE_PROLOGUE_LEN: usize = 6;
/// Where the kind-2 clone allocates its object and reads the movement at +148h.
const CLONE_ALLOCATES: usize = 0x19E_353E;

/// The bytes around [`CLONE`] the guard relies on, each with where it is: the prologue, the
/// default way out with no clone, the dispatch, and the kind-2 clone's allocation.
pub(super) fn clone_context() -> [(usize, &'static [u8]); 4] {
    [
        (
            CLONE - CLONE_PROLOGUE_LEN,
            &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28],
        ),
        (
            NO_CLONE,
            &[0x48, 0x89, 0xF8, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xC3],
        ),
        (
            DISPATCH,
            &[0x31, 0xFF, 0x83, 0xC0, 0xFD, 0x83, 0xF8, 0x2B, 0x77, 0xE7],
        ),
        (
            CLONE_ALLOCATES,
            &[
                0xE8, 0xCD, 0x94, 0x92, 0xFF, 0x48, 0x85, 0xC0, 0x74, 0x86, 0x48, 0x8B, 0x96, 0x48,
                1, 0, 0, 0x48, 0x89, 0xC1, 0x48, 0x89, 0xC7, 0xE8, 0xC6, 0xCE, 0xB0, 1,
            ],
        ),
    ]
}

/// The missing movement's stub: a kind-4 task without its movement gets no clone.
pub(super) fn clone_guard(base: usize) -> Vec<u8> {
    let mut stub = CLONE_HEAD[..9].to_vec();
    stub.extend_from_slice(&[
        0x83, 0xF8, 4, 0x75, 26, // other kind: original comparison
        0x48, 0x83, 0xBE, 0x48, 1, 0, 0, 0, // cmp qword [rsi+148h],0
        0x75, 16, // present: original comparison
        0x31, 0xFF, // edi = 0 as on the default path
    ]);
    stub.extend_from_slice(&jump(base + NO_CLONE));
    stub.extend_from_slice(&[0x83, 0xF8, 2, 0x75, 14]);
    stub.extend_from_slice(&jump(base + CLONE + CLONE_HEAD.len()));
    stub.extend_from_slice(&jump(base + DISPATCH));
    stub
}
