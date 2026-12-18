// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/native_guards.rs`. Changed by the ROME VI contributors, 2026: split by what
// the guards protect (people, objects and the world here), the shared code pieces moved to `code.rs`, and the addresses the
// stubs go on to named here.

//! Guards in the game's code for people, objects and the world: a linked object gone midway,
//! a model without its info, the world unloaded, a ground check, contact lists given back by
//! two jobs at once, a list that is not there, a blip looked up before the map has its list.
//! Position independent; the failure targets belong to the original functions.

use super::code::{call, conditional, jump, near_target};

/// A state machine's running update uses the object at its +780h, calls four
/// helpers, then uses it again without looking: a read of 0 at title+0x812893
/// (2026-12-12, in a car as ~30 shared people and cars went away).
pub(super) const LINK_AT: usize = 0x81_2884;
pub(super) const LINK_BYTES: [u8; 24] = [
    0x48, 0x8B, 0x8E, 0x80, 7, 0, 0, // mov rcx,[rsi+780h]
    0x48, 0x8D, 0x7C, 0x24, 0x20, // lea rdi,[rsp+20h]
    0x48, 0x89, 0xFA, // mov rdx,rdi
    0x48, 0x8B, 0x01, // mov rax,[rcx]
    0xFF, 0x90, 0xB0, 0, 0, 0, // call [rax+B0h]
];
/// Where the same update goes when the object is gone before it starts: it
/// clears its flag, moves to its last state and returns. It needs RSI only.
pub(super) const LINK_GONE: usize = 0x81_299C;
pub(super) const LINK_GONE_BYTES: [u8; 26] = [
    0x80, 0xA6, 4, 8, 0, 0, 0xDF, 0x48, 0x89, 0xF1, 0x66, 0xBA, 4, 0, 0xE8, 0xB1, 0x0C, 0, 0, 0x31,
    0xFF, 0xE9, 0x52, 0xFF, 0xFF, 0xFF,
];

/// A person's model flags read for a second object (sub at title+625430):
/// its model info, looked up by the archetype id at +9Ch, is used without a
/// check and faults (read of 15h at title+62569D) when the id has none.
/// Fluxer ticket 20, builds 192-193, about ten minutes into busy servers.
/// Its sibling lookup (title+62545B) is checked; with no model info the
/// guard takes the way the code goes when neither flag is set.
pub(super) const MODEL_FLAGS_AT: usize = 0x62_568F;
pub(super) const MODEL_FLAGS_BYTES: [u8; 14] = [
    0x48, 0x89, 0xCB, // mov rbx,rcx
    0x8B, 0x89, 0x9C, 0, 0, 0, // mov ecx,[rcx+9Ch]
    0xE8, 0xE3, 0x0B, 0x8D, 0x04, // call title+4EF6280 (model info)
];
/// Where the code goes with neither flag set, `mov rcx,rbx` done first.
pub(super) const MODEL_FLAGS_NONE: usize = 0x62_54D2;
pub(super) const MODEL_FLAGS_NONE_BYTES: [u8; 5] = [0xE8, 0x89, 0x0C, 0x8D, 0x04];
pub(super) const MODEL_INFO: usize = 0x4EF_6280;

/// [`MODEL_FLAGS_AT`]: the lookup, then on to the flag tests only with an answer.
pub(super) fn model_flags(resume: usize, none: usize, lookup: usize) -> Vec<u8> {
    let mut code = MODEL_FLAGS_BYTES[..9].to_vec();
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&[0x48, 0x85, 0xC0, 0x74, 0]); // test rax,rax; jz none
    let branch = code.len() - 1;
    code.extend_from_slice(&jump(resume));
    code[branch] = u8::try_from(code.len() - branch - 1).expect("short guard branch");
    code.extend_from_slice(&[0x48, 0x89, 0xD9]); // mov rcx,rbx
    code.extend_from_slice(&jump(none));
    code
}

/// The linked object, looked at again after the helpers ([`LINK_AT`]).
pub(super) fn link(resume: usize, gone: usize) -> Vec<u8> {
    let mut code = LINK_BYTES[..7].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx,rcx
    let absent = conditional(&mut code, 0x84);
    code.extend_from_slice(&LINK_BYTES[7..]);
    code.extend_from_slice(&jump(resume));
    let fallback = code.len();
    near_target(&mut code, absent, fallback);
    code.extend_from_slice(&jump(gone));
    code
}

/// Unloading the world (a save loaded, or the mode changed) destroys a list
/// of objects one by one. Destroying one can take others on the list with
/// it, and the title stops (`int3` at title+810BC2) when it reaches one that
/// is gone: seen 2026-12-08 and 2026-12-12, loading a save from free roam.
/// The guard makes the title's own check and leaves a gone object be.
pub(super) const DESTROY_AT: usize = 0x81_0BB0;
pub(super) const DESTROY_BYTES: [u8; 19] = [
    0x56, 0x57, 0x53, // push rsi; push rdi; push rbx
    0x48, 0x83, 0xEC, 0x30, // sub rsp,30h
    0x89, 0xCE, // mov esi,ecx
    0xE8, 0x22, 0x5A, 0x75, 0x04, // call 4F665E0 (is it registered?)
    0x84, 0xC0, 0x75, 0x01, 0xCC, // test al,al; jne +1; int3
];
pub(super) const REGISTERED: usize = 0x4F6_65E0;

/// `resume` is what follows [`DESTROY_BYTES`]; `registered` the title's check.
pub(super) fn destroy(resume: usize, registered: usize) -> Vec<u8> {
    let mut code = DESTROY_BYTES[..9].to_vec();
    code.extend_from_slice(&[0x48, 0xB8]); // mov rax,registered
    code.extend_from_slice(&(registered as u64).to_le_bytes());
    code.extend_from_slice(&[0xFF, 0xD0, 0x84, 0xC0]); // call rax; test al,al
    let gone = conditional(&mut code, 0x84);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, gone, out);
    code.extend_from_slice(&[0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0xC3]);
    code
}

/// A character's ground check gathers the contacts under the feet (a list
/// and its count at +1Eh), then takes the nearest. Teleported at that moment,
/// the list was already gone and the count was not: a read of 30h at
/// title+33ADB05 (2026-12-12). No list is taken for no contacts, which the
/// check has its own way out for.
pub(super) const GROUND_AT: usize = 0x33A_E923;
pub(super) const GROUND_BYTES: [u8; 21] = [
    0x0F, 0xB7, 0x5E, 0x1E, // movzx ebx,word [rsi+1Eh]
    0x66, 0x85, 0xDB, // test bx,bx
    0x0F, 0x84, 0xA3, 0, 0, 0, // je 33AE9D3
    0x80, 0xBC, 0x24, 0xD8, 0, 0, 0, 0, // cmp byte [rsp+D8h],0
];
pub(super) const GROUND_NONE: usize = 0x33A_E9D3;
pub(super) const GROUND_NONE_BYTES: [u8; 6] = [0x66, 0x85, 0xDB, 0x0F, 0x95, 0xC0]; // test bx,bx; setne al

/// `resume` follows [`GROUND_BYTES`] and reads the flags of their `cmp`.
pub(super) fn ground(resume: usize, none: usize) -> Vec<u8> {
    let mut code = GROUND_BYTES[..7].to_vec();
    let no_count = conditional(&mut code, 0x84);
    code.extend_from_slice(&[0x48, 0x83, 0x3E, 0x00]); // cmp qword [rsi],0
    let no_list = conditional(&mut code, 0x84);
    code.extend_from_slice(&GROUND_BYTES[13..]);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, no_count, out);
    near_target(&mut code, no_list, out);
    code.extend_from_slice(&[0x31, 0xDB]); // xor ebx,ebx
    code.extend_from_slice(&jump(none));
    code
}

/// A character's or car's lists of contacts are emptied and given back here.
/// Moving it does that (SET_ENTITY_COORDS), while the title's own jobs may be
/// at the same list: one took the list away in the middle of the other's loop
/// (a write to 420h at title+4E51156, 2026-12-11), or both gave it back (the
/// allocator's `int3` at title+3BF4, reported by two players). Now they take
/// turns, and the later one finds the list already given back.
pub(super) const CONTACTS_AT: usize = 0x4E5_10E0;
pub(super) const CONTACTS_BYTES: [u8; 16] = [
    0x56, 0x48, 0x83, 0xEC, 0x20, // push rsi; sub rsp,20h
    0x48, 0x89, 0xCE, 0x8B, 0x49, 0x18, // mov rsi,rcx; mov ecx,[rcx+18h]
    0xE8, 0x40, 0, 2, 0, // call 4E71130
];
pub(super) const CONTACTS_FIRST: usize = 0x4E7_1130;
/// Locks by the list's address, so unrelated ones seldom meet.
pub(super) const CONTACTS_LOCKS: usize = 64;

/// `locks`: [`CONTACTS_LOCKS`] zeroed u32. A lock nobody gives back in some
/// hundred ms (its holder faulted) is taken over: the game never stands
/// still here.
pub(super) fn contacts(resume: usize, first: usize, locks: usize, sleep: usize) -> Vec<u8> {
    let mut code = vec![
        0x48,
        0x83,
        0xEC,
        0x38, // sub rsp,38h
        0x48,
        0x89,
        0x4C,
        0x24,
        0x28, // mov [rsp+28h],rcx
        0x89,
        0xC8,
        0xC1,
        0xE8,
        3, // mov eax,ecx; shr eax,3
        0x83,
        0xE0,
        (CONTACTS_LOCKS - 1) as u8, // and eax,3Fh
        0x49,
        0xBA,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0, // mov r10,locks
        0x4D,
        0x8D,
        0x14,
        0x82, // lea r10,[r10+rax*4]
        0x4C,
        0x89,
        0x54,
        0x24,
        0x20, // mov [rsp+20h],r10
        0xC7,
        0x44,
        0x24,
        0x30,
        0xE8,
        3,
        0,
        0, // mov dword [rsp+30h],1000
    ];
    code[19..27].copy_from_slice(&(locks as u64).to_le_bytes());
    let again = code.len();
    code.extend_from_slice(&[0xB8, 1, 0, 0, 0, 0x41, 0x87, 2, 0x85, 0xC0]); // mov eax,1; xchg [r10],eax; test eax,eax
    let free = conditional(&mut code, 0x84);
    code.extend_from_slice(&[0xFF, 0x4C, 0x24, 0x30]); // dec dword [rsp+30h]
    let abandoned = conditional(&mut code, 0x84);
    code.extend_from_slice(&[0x83, 0x7C, 0x24, 0x30, 100, 0xF3, 0x90]); // cmp dword [rsp+30h],100; pause
    let spin = conditional(&mut code, 0x8F); // jg
    near_target(&mut code, spin, again);
    code.extend_from_slice(&[0xB9, 1, 0, 0, 0]); // mov ecx,1
    code.extend_from_slice(&call(sleep));
    code.extend_from_slice(&[0x4C, 0x8B, 0x54, 0x24, 0x20, 0xE9, 0, 0, 0, 0]); // mov r10,[rsp+20h]; jmp again
    let back = code.len() - 4;
    near_target(&mut code, back, again);
    let ours = code.len();
    near_target(&mut code, free, ours);
    near_target(&mut code, abandoned, ours);
    code.extend_from_slice(&[0x48, 0x8B, 0x4C, 0x24, 0x28, 0xE8, 0, 0, 0, 0]); // mov rcx,[rsp+28h]; call the original
    let original = code.len() - 4;
    code.extend_from_slice(&[
        0x4C, 0x8B, 0x54, 0x24, 0x20, // mov r10,[rsp+20h]
        0x41, 0xC7, 2, 0, 0, 0, 0, // mov dword [r10],0
        0x48, 0x83, 0xC4, 0x38, 0xC3, // add rsp,38h; ret
    ]);
    let start = code.len();
    near_target(&mut code, original, start);
    code.extend_from_slice(&CONTACTS_BYTES[..11]);
    code.extend_from_slice(&call(first));
    code.extend_from_slice(&jump(resume));
    code
}

/// What an object holds at +C0h is destroyed, and only then forgotten: two
/// jobs at it destroyed it twice (`int3` at title+3BF4 from title+2C841D,
/// 2026-12-12, as another player's character was made). Taken first now, so
/// one of them gets it.
pub(super) const HELD_AT: usize = 0x518_D310;
pub(super) const HELD_BYTES: [u8; 14] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, // push rsi; push rdi; push rbx; sub rsp,20h
    0x48, 0x8B, 0x81, 0xC0, 0, 0, 0, // mov rax,[rcx+C0h]
];
pub(super) fn held(resume: usize) -> Vec<u8> {
    let mut code = HELD_BYTES[..7].to_vec();
    code.extend_from_slice(&[0x31, 0xC0, 0x48, 0x87, 0x81, 0xC0, 0, 0, 0]); // xor eax,eax; xchg rax,[rcx+C0h]
    code.extend_from_slice(&jump(resume));
    code
}

/// The same for a list that is not there: a read of 4 at title+519FF3C
/// (2026-12-11, just after a seat change failed). No list is as an empty one.
pub(super) const LIST_AT: usize = 0x519_FF3C;
pub(super) const LIST_BYTES: [u8; 17] = [
    0x44, 0x8B, 0x78, 4, 0x4D, 0x85, 0xFF, // mov r15d,[rax+4]; test r15,r15
    0x0F, 0x84, 0x1F, 2, 0, 0, // je 51A0168
    0x48, 0x8B, 0x68, 8, // mov rbp,[rax+8]
];
pub(super) const LIST_EMPTY: usize = 0x51A_0168;
pub(super) fn list(resume: usize, empty: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x85, 0xC0]; // test rax,rax
    let none = conditional(&mut code, 0x84);
    code.extend_from_slice(&LIST_BYTES[..7]);
    let no_entries = conditional(&mut code, 0x84);
    code.extend_from_slice(&LIST_BYTES[13..]);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, none, out);
    near_target(&mut code, no_entries, out);
    code.extend_from_slice(&jump(empty));
    code
}

/// DOES_BLIP_EXIST before the map has its list of blips (a read of 94h at
/// title+4B4C, 5 times from players): no such blip.
pub(super) const BLIP_AT: usize = 0x548_F2D0;
pub(super) const BLIP_BYTES: [u8; 15] = [
    0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, // push rsi,rdi,rbp,rbx; sub rsp,28h
    0x48, 0x8D, 0x71, 0x78, 0x48, 0x89, 0xCF, // lea rsi,[rcx+78h]; mov rdi,rcx
];
/// For a function that starts with `head`: 0 when its object is null.
pub(super) fn nothing(head: &[u8], resume: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x85, 0xC9, 0x75, 3, 0x31, 0xC0, 0xC3];
    code.extend_from_slice(head);
    code.extend_from_slice(&jump(resume));
    code
}
