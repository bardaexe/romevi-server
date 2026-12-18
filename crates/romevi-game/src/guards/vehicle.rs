// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/native_guards.rs`. Changed by the ROME VI contributors, 2026: split by what
// the guards protect (vehicles here), the shared code pieces moved to `code.rs`, and the addresses the
// stubs go on to named here.

//! Guards in the game's vehicle code: a car made or removed a moment ago, or one whose parts,
//! physics, controls or seats are not all there yet. Position independent; the failure targets
//! belong to the original functions, including their cleanup and unwind.

use super::code::{call, conditional, finish, jump, near_target};

// A vehicle-part contact pass reloads the surface after testing its handle.
// That slot can already be empty; the sampler dereferences RDX at +38h after
// entering its TLS lock bookkeeping (the 26EA7A crash on 2026-12-10).
pub(super) const CONTACT_AT: usize = 0x2C_7B4C;
pub(super) const CONTACT_ARGS_AT: usize = 0x2C_7B38;
pub(super) const CONTACT_ARGS: [u8; 20] = [
    0x48, 0x8B, 0x14, 0x08, // mov rdx,[rax+rcx]
    0x8B, 0x4C, 0x24, 0x30, 0x89, 0x4C, 0x24, 0x20, 0x48, 0x8D, 0x8C, 0x24, 0xC0, 0, 0, 0,
];
pub(super) const CONTACT_ZERO_AT: usize = 0x2C_75AE;
pub(super) const CONTACT_ZERO: [u8; 4] = [0xC5, 0xC8, 0x57, 0xF6];
pub(super) const CONTACT_BYTES: [u8; 14] = [
    0xE8, 0xFF, 0x6C, 0xFA, 0xFF, // call 26E850
    0xC5, 0xF8, 0x28, 0x84, 0x24, 0xC0, 0, 0, 0, // vmovaps xmm0,[rsp+C0h]
];
pub(super) const CONTACT_EMPTY: usize = 0x2C_7808;
pub(super) const CONTACT_EMPTY_BYTES: [u8; 18] = [
    0xC4, 0xC1, 0x78, 0x29, 0xB4, 0x3E, 0x50, 0x24, 0, 0, // zero current contact vector
    0x4D, 0x8D, 0x8C, 0x3E, 0x10, 0x1C, 0, 0, // normal per-part continuation
];

pub(super) const VEHICLE_AT: usize = 0x35F_43BA;
pub(super) const COLLISION_AT: usize = 0x505_AC22;
pub(super) const COLLISION_BYTES: [u8; 19] = [
    0x8B, 0xAB, 0x9C, 0, 0, 0, 0x89, 0xE9, 0xE8, 0xC1, 0x61, 0xD4, 0xFF, 0xF6, 0x40, 0x28, 6, 0x75,
    0x11,
];
pub(super) const PARTS_AT: usize = 0x518_D3C0;
pub(super) const PARTS_BYTES: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x98,
    2, 0, 0,
];
pub(super) const STEER_AT: usize = 0x513_64AE;
pub(super) const STEER_BYTES: [u8; 14] = [
    0x4C, 0x8B, 0x81, 0x80, 0x11, 0, 0, 0x48, 0x8B, 0x91, 0x68, 0x11, 0, 0,
];
pub(super) const STEER_ENTRY_AT: usize = 0x513_6380;
pub(super) const STEER_ENTRY: [u8; 35] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x60, 0xC5, 0x78, 0x29, 0x4C, 0x24,
    0x50, 0xC5, 0x78, 0x29, 0x44, 0x24, 0x40, 0xC5, 0xF8, 0x29, 0x7C, 0x24, 0x30, 0xC5, 0xF8, 0x29,
    0x74, 0x24, 0x20,
];
pub(super) const STEER_EXIT_AT: usize = 0x513_66C5;
pub(super) const STEER_EXIT: [u8; 36] = [
    0xC5, 0xF8, 0x28, 0x74, 0x24, 0x20, 0xC5, 0xF8, 0x28, 0x7C, 0x24, 0x30, 0xC5, 0x78, 0x28, 0x44,
    0x24, 0x40, 0xC5, 0x78, 0x28, 0x4C, 0x24, 0x50, 0x48, 0x83, 0xC4, 0x60, 0x5B, 0x5F, 0x5E, 0x41,
    0x5E, 0x41, 0x5F, 0xC3,
];
pub(super) const MOTION_ENTRY_AT: usize = 0x3CF_ED30;
// Only pushes and a stack adjustment: no relative operands to relocate.
pub(super) const MOTION_ENTRY_BYTES: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x28,
    8, 0, 0,
];
pub(super) const MOTION_AT: usize = 0x3D0_3745;
pub(super) const MOTION_BYTES: [u8; 17] = [
    0x89, 0xD9, 0xE8, 0xA4, 0xD6, 9, 1, 0xF6, 0x40, 0x28, 4, 0x0F, 0x85, 0x10, 2, 0, 0,
];
pub(super) const BOUNDARY_AT: usize = 0x3D0_12A9;
pub(super) const BOUNDARY_PROLOGUE_AT: usize = 0x3D0_1280;
pub(super) const BOUNDARY_PROLOGUE: [u8; 41] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x88,
    0, 0, 0, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x70, 0x8B, 0xB1, 0x9C, 0, 0, 0, 0x48, 0x89, 0xCB, 0xC5,
    0xF8, 0x28, 0xF2, 0x49, 0x89, 0xD6,
];
pub(super) const BOUNDARY_BYTES: [u8; 17] = [
    0x89, 0xF1, 0xE8, 0xA0, 0xEC, 0x2C, 1, 0x89, 0xF1, 0x49, 0x89, 0xC5, 0xE8, 0x26, 0xE0, 0x14, 1,
];
pub(super) const SECOND_VEHICLE_AT: usize = 0x388_9977;
pub(super) const SECOND_VEHICLE_BYTES: [u8; 18] = [
    0x89, 0xD9, 0xE8, 0x72, 0x74, 0x51, 1, 0x8B, 0x40, 0x28, 0xA8, 4, 0x0F, 0x84, 0x45, 6, 0, 0,
];
pub(super) const VEHICLE_BYTES: [u8; 16] = [
    0xF6, 0x40, 0x28, 4, 0x0F, 0x84, 0x4A, 0x21, 0, 0, 0x8A, 0x46, 0x31, 0x8A, 0x4E, 0x36,
];

/// Missing contact surfaces take the caller's existing zero-contact path.
/// Check before the sampler acquires its TLS locks, and leave its output
/// scratch unread on failure. Valid calls retain all five original arguments,
/// shadow space, stack alignment, and the subsequent SIMD load/store.
pub(super) fn contact(resume: usize, empty: usize, sampler: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x85, 0xD2]; // test rdx,rdx
    let absent = conditional(&mut code, 0x84);
    code.extend_from_slice(&call(sampler));
    code.extend_from_slice(&CONTACT_BYTES[5..]);
    code.extend_from_slice(&jump(resume));
    let fallback = code.len();
    near_target(&mut code, absent, fallback);
    code.extend_from_slice(&jump(empty));
    code
}

/// A vehicle's physics looks a part up by its number and reads it without
/// looking: a read of 10h at title+DE33DF (2026-12-11, a quarter second after
/// another player's car was made). No part is as a part of another kind.
pub(super) const PIECE_AT: usize = 0xDE_33DB;
pub(super) const PIECE_BYTES: [u8; 15] = [
    0x4A, 0x8B, 0x0C, 0xF9, // mov rcx,[rcx+r15*8]
    0x80, 0x79, 0x10, 8, 0x75, 0x41, // cmp byte [rcx+10h],8; jne DE3426
    0x48, 0x89, 0xD9, 0x89, 0xC2, // mov rcx,rbx; mov edx,eax
];
pub(super) const PIECE_OTHER: usize = 0xDE_3426;
pub(super) fn piece(resume: usize, other: usize) -> Vec<u8> {
    let mut code = PIECE_BYTES[..4].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx,rcx
    let none = conditional(&mut code, 0x84);
    code.extend_from_slice(&PIECE_BYTES[4..8]);
    let unlike = conditional(&mut code, 0x85);
    code.extend_from_slice(&PIECE_BYTES[10..]);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, none, out);
    near_target(&mut code, unlike, out);
    code.extend_from_slice(&jump(other));
    code
}

/// A car's part is looked up in its model's list of parts before the model has
/// one: a read of 8Ch past part 6 of no list, at title+521968B (2026-12-13,
/// while copies of traffic cars were being made again). The game skips a part
/// marked 1 there; a part of no list is skipped the same way.
pub(super) const MODEL_PART_AT: usize = 0x521_967C;
pub(super) const MODEL_PART_BYTES: [u8; 15] = [
    0x48, 0x8B, 0x4E, 0x30, // mov rcx,[rsi+30h]
    0x49, 0x69, 0xC7, 0xB0, 1, 0, 0, // imul rax,r15,1B0h
    0x48, 3, 0x41, 0x18, // add rax,[rcx+18h]
];
pub(super) const MODEL_PART_SKIP: usize = 0x521_96AA;
pub(super) fn model_part(resume: usize, skip: usize) -> Vec<u8> {
    let mut code = MODEL_PART_BYTES[..4].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx,rcx
    let no_model = conditional(&mut code, 0x84);
    code.extend_from_slice(&[0x48, 0x83, 0x79, 0x18, 0]); // cmp qword [rcx+18h],0
    let no_list = conditional(&mut code, 0x84);
    code.extend_from_slice(&MODEL_PART_BYTES[4..]);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, no_model, out);
    near_target(&mut code, no_list, out);
    code.extend_from_slice(&[0xC5, 0xF8, 0x57, 0xC0]); // vxorps xmm0,xmm0,xmm0
    code.extend_from_slice(&jump(skip));
    code
}

/// SET_PED_INTO_VEHICLE on a car made a moment ago: starting the driver's
/// animation asks for what it works on from a context that is not there yet
/// (a read of 20h at title+4E6EA30, 2026-12-13). larp then refuses the native
/// for the rest of the run, and every other player's driver floated over
/// their car. Both callers on the way take "nothing", as for number -1.
pub(super) const SUBJECT_AT: usize = 0x4E6_EA20;
pub(super) const SUBJECT_BYTES: [u8; 16] = [
    0x83, 0xFA, 0xFF, 0x74, 0x11, // cmp edx,-1; je 4E6EA36
    0x8D, 0x42, 0xFD, 0x83, 0xF8, 1, 0x76, 0x0C, // lea eax,[rdx-3]; cmp eax,1; jbe 4E6EA39
    0x48, 0x63, 0xC2, // movsxd rax,edx
];
pub(super) const SUBJECT_NONE: usize = 0x4E6_EA36;
pub(super) const SUBJECT_OTHER: usize = 0x4E6_EA39;
pub(super) fn subject(resume: usize, none: usize, other: usize) -> Vec<u8> {
    let mut code = SUBJECT_BYTES[..3].to_vec();
    let unnumbered = conditional(&mut code, 0x84);
    code.extend_from_slice(&SUBJECT_BYTES[5..11]);
    let elsewhere = conditional(&mut code, 0x86);
    code.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx,rcx
    let no_context = conditional(&mut code, 0x84);
    code.extend_from_slice(&SUBJECT_BYTES[13..]);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, unnumbered, out);
    near_target(&mut code, no_context, out);
    code.extend_from_slice(&jump(none));
    let out = code.len();
    near_target(&mut code, elsewhere, out);
    code.extend_from_slice(&jump(other));
    code
}

/// SET_VEHICLE_HANDBRAKE on a car that has no controls yet (a read of 28h at
/// title+4EC3179, 7 times from players by 2026-12-12). It matters beyond the
/// call: larp refuses a native that faulted for the rest of the run.
pub(super) const HANDBRAKE_AT: usize = 0x529_9B00;
pub(super) const HANDBRAKE_BYTES: [u8; 17] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, // push rsi; push rdi; push rbx; sub rsp,40h
    0x89, 0xD3, 0x48, 0x89, 0xCE, // mov ebx,edx; mov rsi,rcx
    0xE8, 0xBF, 0x5E, 0xD3, 0xFF, // call 4FCF9D0
];
pub(super) const HANDBRAKE_FIRST: usize = 0x4FC_F9D0;
pub(super) fn handbrake(resume: usize, first: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x85, 0xC9, 0x75, 3, 0x31, 0xC0, 0xC3]; // test rcx,rcx; jne +3; xor eax,eax; ret
    code.extend_from_slice(&HANDBRAKE_BYTES[..12]);
    code.extend_from_slice(&call(first));
    code.extend_from_slice(&jump(resume));
    code
}

/// SET_VEHICLE_STEER_BIAS, the same (title+4EC2F65): the value is not found.
pub(super) const CONTROL_AT: usize = 0x4EC_2F60;
pub(super) const CONTROL_BYTES: [u8; 15] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x8B, 0x41, 0x28, // push r14,rsi,rdi,rbx; mov eax,[rcx+28h]
    0x49, 0x89, 0xD0, 0x49, 0xC1, 0xE8, 0x20, // mov r8,rdx; shr r8,20h
];

/// The collision target can be another, retiring vehicle, even while the
/// current vehicle is complete. Missing target data takes the existing common
/// collision continuation, retaining the original query/event flow.
pub(super) fn collision(resume: usize, common: usize, lookup: usize) -> Vec<u8> {
    let mut code = COLLISION_BYTES[..8].to_vec(); // original EBP handle and ECX
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&[0x48, 0x85, 0xC0, 0x74, 0]);
    code.extend_from_slice(&[0xF6, 0x40, 0x28, 6, 0x75, 0]);
    finish(code, &[28, 34], resume, common)
}

/// Both specialized vehicle-part callers enter here with their part state in
/// RDX. Check the requirements of the steering and displacement consumers
/// before changing any part. Parts with no physics-dependent work still run.
/// No helper is called; all arguments and incoming stack slots remain intact.
pub(super) fn parts(resume: usize) -> Vec<u8> {
    let mut code = vec![0x50, 0x41, 0x52, 0x41, 0x53, 0x48, 0x85, 0xD2];
    let mut failures = vec![conditional(&mut code, 0x84)];
    code.extend_from_slice(&[0x8B, 0x82, 0x94, 0, 0, 0, 0x85, 0xC0]);
    let empty = conditional(&mut code, 0x8E);
    code.extend_from_slice(&[0x4C, 0x8B, 0x92, 0x98, 0, 0, 0, 0x4D, 0x85, 0xD2]);
    failures.push(conditional(&mut code, 0x84));
    let again = code.len();
    code.extend_from_slice(&[0x4D, 0x8B, 0x1A, 0x4D, 0x85, 0xDB]);
    failures.push(conditional(&mut code, 0x84));
    // The steering update always reads the part's configuration.
    code.extend_from_slice(&[0x49, 0x83, 0xBB, 0x68, 0x11, 0, 0, 0]);
    failures.push(conditional(&mut code, 0x84));
    // 518DCC0 needs physics when any XYZ displacement at +930h is nonzero.
    // Test float bit patterns without changing XMM arguments; ignore -0 too.
    code.push(0x50);
    code.extend_from_slice(&[0x41, 0x8B, 0x83, 0x30, 9, 0, 0]);
    code.extend_from_slice(&[0x41, 0x0B, 0x83, 0x34, 9, 0, 0]);
    code.extend_from_slice(&[0x41, 0x0B, 0x83, 0x38, 9, 0, 0]);
    code.extend_from_slice(&[0x25, 0xFF, 0xFF, 0xFF, 0x7F, 0x58]);
    let displaced = conditional(&mut code, 0x85);
    // 5136380 needs physics only when bit 4 in the part flags is set.
    code.extend_from_slice(&[0x41, 0xF6, 0x83, 0x98, 0x11, 0, 0, 4]);
    let independent = conditional(&mut code, 0x84);
    let physics = code.len();
    near_target(&mut code, displaced, physics);
    code.extend_from_slice(&[0x49, 0x83, 0xBB, 0x80, 0x11, 0, 0, 0]);
    failures.push(conditional(&mut code, 0x84));
    let next = code.len();
    near_target(&mut code, independent, next);
    code.extend_from_slice(&[0x49, 0x83, 0xC2, 8, 0xFF, 0xC8]);
    let back = conditional(&mut code, 0x85);
    near_target(&mut code, back, again);
    let original = code.len();
    near_target(&mut code, empty, original);
    code.extend_from_slice(&[0x41, 0x5B, 0x41, 0x5A, 0x58]);
    code.extend_from_slice(&PARTS_BYTES);
    code.extend_from_slice(&jump(resume));
    let failure = code.len();
    for branch in failures {
        near_target(&mut code, branch, failure);
    }
    code.extend_from_slice(&[0x41, 0x5B, 0x41, 0x5A, 0x58, 0x31, 0xC0, 0xC3]);
    code
}

/// Revalidate the physics object at the read, including callers outside the
/// specialized part pass. A missing object uses the verified original unwind;
/// the existing pose/steering state remains available for a subsequent update.
pub(super) fn steer(resume: usize, unwind: usize) -> Vec<u8> {
    let mut code = STEER_BYTES.to_vec();
    code.extend_from_slice(&[0x4D, 0x85, 0xC0, 0x74, 14]);
    code.extend_from_slice(&jump(resume));
    code.extend_from_slice(&[0x31, 0xC0]);
    code.extend_from_slice(&jump(unwind));
    code
}

/// The second physics phase has a separate entry, not reached through the
/// earlier 3D01280 dispatcher. Check before its first getter or side effect.
/// Preserve every volatile GPR and XMM argument register around our extra call.
pub(super) fn motion_entry(resume: usize, lookup: usize) -> Vec<u8> {
    let mut code = vec![
        0x50, // preserve RAX even on the bypass path
        0x8B, 0x81, 0x9C, 0, 0, 0, // mov eax,[rcx+9Ch]
        0x25, 0, 0, 0x3E, 0, 0x3D, 0, 0, 4, 0,
        0x58, // pop rax; leaves the comparison flags intact
        0x0F, 0x85, 0, 0, 0, 0, // non-vehicle => original
        0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53,
        // Seven pushes align RSP for CALL. Shadow space plus six XMM saves.
        0x48, 0x81, 0xEC, 0x80, 0, 0, 0,
    ];
    for reg in 0..6u8 {
        code.extend_from_slice(&[0xF3, 0x0F, 0x7F, 0x44 + 8 * reg, 0x24, 0x20 + 16 * reg]);
    }
    code.extend_from_slice(&[0x8B, 0x89, 0x9C, 0, 0, 0]);
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&[0x48, 0x85, 0xC0]);
    for reg in 0..6u8 {
        code.extend_from_slice(&[0xF3, 0x0F, 0x6F, 0x44 + 8 * reg, 0x24, 0x20 + 16 * reg]);
    }
    // LEA and POP preserve the lookup's zero flag until the conditional jump.
    code.extend_from_slice(&[
        0x48, 0x8D, 0xA4, 0x24, 0x80, 0, 0, 0, 0x41, 0x5B, 0x41, 0x5A, 0x41, 0x59, 0x41, 0x58,
        0x5A, 0x59, 0x58, 0x0F, 0x84, 0, 0, 0, 0,
    ]);
    let fail_branch = code.len() - 4;
    let original = code.len();
    code[20..24].copy_from_slice(&((original - 24) as i32).to_le_bytes());
    code.extend_from_slice(&MOTION_ENTRY_BYTES);
    code.extend_from_slice(&jump(resume));
    let failure = code.len();
    code[fail_branch..fail_branch + 4]
        .copy_from_slice(&((failure - fail_branch - 4) as i32).to_le_bytes());
    code.extend_from_slice(&[0x31, 0xC0, 0xC3]);
    code
}

/// The observed crash: unlike the earlier consumer, bit 4 SET takes the exit.
/// Recheck immediately after the original lookup, without caching its result.
pub(super) fn motion(resume: usize, failure: usize, lookup: usize) -> Vec<u8> {
    let mut code = vec![0x89, 0xD9];
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&[0x48, 0x85, 0xC0, 0x74, 0]);
    code.extend_from_slice(&[0xF6, 0x40, 0x28, 4, 0x75, 0]);
    finish(code, &[22, 28], resume, failure)
}

// Exact inverse of the shared caller's completed prologue. Used only before
// any original component getter, lock or job submission has run.
pub(super) const BOUNDARY_EPILOGUE: [u8; 26] = [
    0xC5, 0xF8, 0x28, 0x74, 0x24, 0x70, 0x48, 0x81, 0xC4, 0x88, 0, 0, 0, 0x5B, 0x5D, 0x5F, 0x5E,
    0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0xC3,
];

/// Reject incomplete pool-2 vehicle updates before dispatching any component
/// updates. Other pool types must retain their original behavior: the vehicle
/// lookup intentionally returns null for those types, including player peds.
pub(super) fn boundary(resume: usize, lookup: usize, first: usize, second: usize) -> Vec<u8> {
    let mut code = vec![
        0x89, 0xF0, // mov eax,esi (the entity handle)
        0x25, 0, 0, 0x3E, 0, // and eax,3E0000h
        0x3D, 0, 0, 4, 0, // cmp eax,40000h (pool 2 only)
        0x75, 0, // jne original
        0x89, 0xF1, // mov ecx,esi
    ];
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&[0x48, 0x85, 0xC0, 0x75, 0]); // non-null => original
    code.extend_from_slice(&[0x31, 0xC0]);
    code.extend_from_slice(&BOUNDARY_EPILOGUE);
    let original = code.len();
    code[13] = (original - 14) as u8;
    code[36] = (original - 37) as u8;
    code.extend_from_slice(&[0x89, 0xF1]);
    code.extend_from_slice(&call(first));
    code.extend_from_slice(&[0x89, 0xF1, 0x49, 0x89, 0xC5]); // original ECX and R13
    code.extend_from_slice(&call(second));
    code.extend_from_slice(&jump(resume));
    code
}

/// Revalidate at the later consumer as well. A boundary check alone cannot
/// guarantee that a component remains present after intervening callbacks.
pub(super) fn second_vehicle(resume: usize, failure: usize, lookup: usize) -> Vec<u8> {
    let mut code = vec![0x89, 0xD9]; // original mov ecx,ebx
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&[0x48, 0x85, 0xC0, 0x74, 0]);
    code.extend_from_slice(&[0x8B, 0x40, 0x28, 0xA8, 4, 0x74, 0]);
    finish(code, &[22, 29], resume, failure)
}

pub(super) fn vehicle(resume: usize, failure: usize) -> Vec<u8> {
    finish(
        vec![
            0x48, 0x85, 0xC0, 0x74, 0, // test rax,rax; jz failure
            0xF6, 0x40, 0x28, 4, 0x74, 0, // original bit test; jz failure
            0x8A, 0x46, 0x31, 0x8A, 0x4E, 0x36, // original AL/CL loads
        ],
        &[4, 10],
        resume,
        failure,
    )
}

// Where the guards above go on, as FasterMP's installer (`crashfix.rs`) names them.

/// The vehicle update's existing early return, for an absent vehicle record ([`VEHICLE_AT`]).
pub(super) const VEHICLE_FAILURE: usize = 0x35F_650E;
/// The lookup of an entity's vehicle record by handle, null for another pool's entity.
pub(super) const VEHICLE_LOOKUP: usize = 0x4DA_0DF0;
/// The two component getters the shared caller runs after [`BOUNDARY_BYTES`].
pub(super) const BOUNDARY_FIRST: usize = 0x4FC_FF50;
pub(super) const BOUNDARY_SECOND: usize = 0x4E4_F2E0;
/// The later consumer's way out when its bit test fails ([`SECOND_VEHICLE_AT`]).
pub(super) const SECOND_VEHICLE_FAILURE: usize = 0x388_9FCE;
/// The motion consumer's way out when its bit test fails ([`MOTION_AT`]).
pub(super) const MOTION_FAILURE: usize = 0x3D0_3966;
/// The collision code's common continuation ([`COLLISION_AT`]).
pub(super) const COLLISION_COMMON: usize = 0x505_AC46;
/// The contact surface's sampler, the call in [`CONTACT_BYTES`].
pub(super) const CONTACT_SAMPLER: usize = 0x26_E850;
