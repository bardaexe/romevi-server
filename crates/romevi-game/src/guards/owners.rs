// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP: `mods/sixm/src/native_guards.rs`
// (`serial` and the owner map's constants, `task_link` and its constants: commit 961e3dcc;
// `record_owner`, `handle` and their constants: commit bcd2830b; and their tests). Changed by
// the ROME VI contributors, 2026: the stubs count nothing (the framework logs which guards went
// in, not how often they took over), the owner map's lock is a word of its own, and the bytes of
// each way out are checked by the installer's list (`sites.rs`).

//! Guards for what a person's or an object's owner holds: an owner's map of the entities
//! touching it, worked on by two jobs at once; a person's motion task's link to an object that
//! was freed; a person's record whose owner went; an object's update whose handle went.
//! Position independent; the ways out belong to the original functions.

use super::code::{call, conditional, jump, near_target};

/// An entity's owner (a car, for someone in it) keeps a map of the entities touching it at
/// owner+228h. A job (title+4718CC0, sent when an entity is moved or attached) looks the pair up
/// there and adds or updates it; another job (title+47176F0) looks it up and takes it out. With
/// many people about, two of them work on one owner's map at once: one grows the map while the
/// other reads its old buckets (a wild read at title+1B392D5, the commonest crash with three to
/// six players), or both give the old buckets back (the allocator's `int3` at title+3BF4 under
/// title+4718DDA). These are the only callers of the map's lookup, add and update, and nothing
/// they call waits for a job or takes a lock of the game's: the two now run one at a time, under
/// one lock for every owner (each runs for microseconds).
///
/// `push r15; push r14; push r12; push rsi; push rdi; push rbx; sub rsp,28h; mov edx,[rcx+4]`:
/// no relative operand.
pub(super) const OWNER_JOB_AT: usize = 0x471_8CC0;
pub(super) const OWNER_JOB_BYTES: [u8; 16] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x8B, 0x51, 0x04,
];
/// `push rsi; push rdi; push rbx; sub rsp,20h; mov edx,[rcx]; cmp rdx,1FFFFh`.
pub(super) const OWNER_READ_AT: usize = 0x471_76F0;
pub(super) const OWNER_READ_BYTES: [u8; 16] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x11, 0x48, 0x81, 0xFA, 0xFF, 0xFF, 0x01, 0x00,
];
/// Where the job reads the map (`mov r14,[rax+228h]`), to know the function is the one meant.
pub(super) const OWNER_JOB_MAP_AT: usize = 0x471_8D90;
pub(super) const OWNER_JOB_MAP_BYTES: [u8; 7] = [0x4C, 0x8B, 0xB0, 0x28, 2, 0, 0];
/// Where the reader reads the map (`mov rbx,[rax+228h]`).
pub(super) const OWNER_READ_MAP_AT: usize = 0x471_77D1;
pub(super) const OWNER_READ_MAP_BYTES: [u8; 7] = [0x48, 0x8B, 0x98, 0x28, 2, 0, 0];

/// How many times a waiter tries the lock before it takes it over: a holder that has not given
/// it back by then faulted inside and never will.
const SERIAL_TRIES: u32 = 1000;
/// Below this many tries left, a waiter sleeps between tries instead of spinning.
const SERIAL_SPINS_LEFT: u8 = 100;

/// For a function of one argument (RCX) that starts with `head`: run it only while holding the
/// u32 at `lock`, as the contact lists' guard does (a lock not given back after
/// [`SERIAL_TRIES`] tries, its holder faulted, is taken over).
pub(super) fn serial(head: &[u8], resume: usize, lock: usize, sleep: usize) -> Vec<u8> {
    let mut code = vec![
        0x48, 0x83, 0xEC, 0x38, // sub rsp,38h
        0x48, 0x89, 0x4C, 0x24, 0x28, // mov [rsp+28h],rcx
        0x49, 0xBA, // mov r10,lock
    ];
    code.extend_from_slice(&(lock as u64).to_le_bytes());
    code.extend_from_slice(&[0x4C, 0x89, 0x54, 0x24, 0x20]); // mov [rsp+20h],r10
    code.extend_from_slice(&[0xC7, 0x44, 0x24, 0x30]); // mov dword [rsp+30h],tries
    code.extend_from_slice(&SERIAL_TRIES.to_le_bytes());
    let again = code.len();
    code.extend_from_slice(&[0xB8, 1, 0, 0, 0, 0x41, 0x87, 2, 0x85, 0xC0]); // mov eax,1; xchg [r10],eax; test eax,eax
    let free = conditional(&mut code, 0x84);
    code.extend_from_slice(&[0xFF, 0x4C, 0x24, 0x30]); // dec dword [rsp+30h]
    let abandoned = conditional(&mut code, 0x84);
    code.extend_from_slice(&[0x83, 0x7C, 0x24, 0x30, SERIAL_SPINS_LEFT, 0xF3, 0x90]); // cmp dword [rsp+30h],spins; pause
    let spin = conditional(&mut code, 0x8F); // jg again
    near_target(&mut code, spin, again);
    code.extend_from_slice(&[0xB9, 1, 0, 0, 0]); // mov ecx,1: a millisecond
    code.extend_from_slice(&call(sleep));
    code.extend_from_slice(&[0x4C, 0x8B, 0x54, 0x24, 0x20, 0xE9, 0, 0, 0, 0]); // mov r10,[rsp+20h]; jmp again
    let back = code.len() - 4;
    near_target(&mut code, back, again);
    let ours = code.len();
    for branch in [free, abandoned] {
        near_target(&mut code, branch, ours);
    }
    code.extend_from_slice(&[0x48, 0x8B, 0x4C, 0x24, 0x28, 0xE8, 0, 0, 0, 0]); // mov rcx,[rsp+28h]; call the function
    let function = code.len() - 4;
    code.extend_from_slice(&[
        0x4C, 0x8B, 0x54, 0x24, 0x20, // mov r10,[rsp+20h]
        0x41, 0xC7, 2, 0, 0, 0, 0, // mov dword [r10],0
        0x48, 0x83, 0xC4, 0x38, 0xC3, // add rsp,38h; ret
    ]);
    let start = code.len();
    near_target(&mut code, function, start);
    code.extend_from_slice(head);
    code.extend_from_slice(&jump(resume));
    code
}

/// A person's motion task asks what its controller's link at +18h is (`mov rcx,[r14+18h];
/// test; jz none; mov rax,[rcx]; mov edx,342FB499h`, then `call [rax+8]`, a type check). The
/// link is not owned: the object behind it can be freed and its memory used again, and the call
/// reads a vtable that is not one (a wild read at title+9F2500, and the same code at
/// title+A7B72F, with big crowds). The guard checks the object's vtable first: in the title's
/// read-only data, aligned, its entry +8 in the title's code and not the title's stop. Otherwise
/// the task takes its own way for no link (both answers 0).
pub(super) const TASK_AT: usize = 0x9F_24EB;
pub(super) const TASK_BYTES: [u8; 21] = [
    0x49, 0x8B, 0x4E, 0x18, 0x48, 0x85, 0xC9, 0x0F, 0x84, 0x9D, 0, 0, 0, 0x48, 0x8B, 0x01, 0xBA,
    0x99, 0xB4, 0x2F, 0x34,
];
pub(super) const TASK_NONE: usize = 0x9F_2595;
/// `xor eax,eax; mov [rsi],eax; mov [rdi],eax`.
pub(super) const TASK_NONE_BYTES: [u8; 6] = [0x31, 0xC0, 0x89, 0x06, 0x89, 0x07];
pub(super) const TWIN_AT: usize = 0xA7_B71A;
pub(super) const TWIN_BYTES: [u8; 21] = [
    0x49, 0x8B, 0x4E, 0x18, 0x48, 0x85, 0xC9, 0x0F, 0x84, 0xAC, 0, 0, 0, 0x48, 0x8B, 0x01, 0xBA,
    0x99, 0xB4, 0x2F, 0x34,
];
pub(super) const TWIN_NONE: usize = 0xA7_B7D3;
/// `xor eax,eax; mov [rdi],eax; mov [rsi],eax`.
pub(super) const TWIN_NONE_BYTES: [u8; 6] = [0x31, 0xC0, 0x89, 0x07, 0x89, 0x06];
/// The title's `call [rax+8]` right after either, which stays its own.
pub(super) const TASK_CALL: [u8; 3] = [0xFF, 0x50, 0x08];
/// How many of [`TASK_BYTES`] come before the `jz`: the link read and its test.
const TASK_TEST_END: usize = 7;
/// Where the `jz` ends and the vtable's read starts.
const TASK_READ_AT: usize = 13;
/// Where the vtable's read ends and the type's load starts.
const TASK_TYPE_AT: usize = 16;
/// The title's code, as offsets from its base: this build's section, valid wherever the
/// guard's bytes are this build's.
pub(super) const TITLE_CODE: (usize, usize) = (0x1000, 0x5F4_1000);
/// The title's read-only data (two parts with the imports between), as offsets from its base.
pub(super) const TITLE_RDATA: (usize, usize) = (0x5F4_1000, 0x67E_2000);
/// The low bits an aligned vtable has clear.
const VTABLE_ALIGNMENT_BITS: u8 = 7;

/// A range of the title, as absolute addresses.
pub(super) struct Range {
    pub(super) from: usize,
    pub(super) to: usize,
}

/// `load` an immediate, `cmp`, and a branch on `condition`; where its displacement is.
fn compare(code: &mut Vec<u8>, load: [u8; 2], value: usize, cmp: [u8; 3], condition: u8) -> usize {
    code.extend_from_slice(&load);
    code.extend_from_slice(&(value as u64).to_le_bytes());
    code.extend_from_slice(&cmp);
    conditional(code, condition)
}

/// For [`TASK_AT`] or [`TWIN_AT`]: `call_at` is the title's `call [rax+8]`, `none` its way for
/// no link; `vtables` and `code_range` absolute ranges, `stop` the title's stop.
pub(super) fn task_link(
    call_at: usize,
    none: usize,
    vtables: &Range,
    code_range: &Range,
    stop: usize,
) -> Vec<u8> {
    let mut code = TASK_BYTES[..TASK_TEST_END].to_vec(); // mov rcx,[r14+18h]; test rcx,rcx
    let no_link = conditional(&mut code, 0x84);
    code.extend_from_slice(&TASK_BYTES[TASK_READ_AT..TASK_TYPE_AT]); // mov rax,[rcx]
    let (r8, rax_r8) = ([0x49, 0xB8], [0x4C, 0x39, 0xC0]); // mov r8,imm; cmp rax,r8
    let mut bad = vec![
        compare(&mut code, r8, vtables.from, rax_r8, 0x82), // jb
        compare(&mut code, r8, vtables.to, rax_r8, 0x83),   // jae
    ];
    code.extend_from_slice(&[0xA8, VTABLE_ALIGNMENT_BITS]); // test al,7
    bad.push(conditional(&mut code, 0x85));
    code.extend_from_slice(&[0x4C, 0x8B, 0x40, 0x08]); // mov r8,[rax+8]
    let (r9, r8_r9) = ([0x49, 0xB9], [0x4D, 0x39, 0xC8]); // mov r9,imm; cmp r8,r9
    bad.push(compare(&mut code, r9, code_range.from, r8_r9, 0x82));
    bad.push(compare(&mut code, r9, code_range.to, r8_r9, 0x83));
    bad.push(compare(&mut code, r9, stop, r8_r9, 0x84));
    code.extend_from_slice(&TASK_BYTES[TASK_TYPE_AT..]); // mov edx,342FB499h
    code.extend_from_slice(&jump(call_at));
    let turned_away = code.len();
    for branch in bad {
        near_target(&mut code, branch, turned_away);
    }
    near_target(&mut code, no_link, turned_away);
    code.extend_from_slice(&jump(none));
    code
}

/// A person's update looks up a record of the person's by its handle and asks about its slots
/// (title+4EFD380), which reads the record's owner at +10h without looking and then the owner's
/// handle at +9Ch. The record is found while its owner is gone (the person being taken down, or
/// the record's place used again): a read of 9Ch at title+4EFD38F, with other players about. No
/// owner now takes the function's own way for an owner it can't find: nothing done, 0.
///
/// `mov rax,[rcx+10h]; mov rdi,rcx; mov esi,edx; mov ecx,[rax+9Ch]`, then the owner's lookup.
pub(super) const RECORD_OWNER_AT: usize = 0x4EF_D386;
pub(super) const RECORD_OWNER_BYTES: [u8; 15] = [
    0x48, 0x8B, 0x41, 0x10, 0x48, 0x89, 0xCF, 0x89, 0xD6, 0x8B, 0x88, 0x9C, 0, 0, 0,
];
/// How many of [`RECORD_OWNER_BYTES`] come before the owner's handle is read.
const RECORD_OWNER_READ_AT: usize = 9;
/// Where the lookup's empty answer goes: its frame given back, RAX 0.
pub(super) const RECORD_OWNER_NONE: usize = 0x4EF_D3D1;
/// `add rsp,28h; pop rdi; pop rsi; ret`.
pub(super) const RECORD_OWNER_NONE_BYTES: [u8; 7] = [0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xC3];

/// [`RECORD_OWNER_AT`]: no owner is as an owner not found.
pub(super) fn record_owner(resume: usize, none: usize) -> Vec<u8> {
    let mut code = RECORD_OWNER_BYTES[..RECORD_OWNER_READ_AT].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xC0]); // test rax,rax
    let gone = conditional(&mut code, 0x84);
    code.extend_from_slice(&RECORD_OWNER_BYTES[RECORD_OWNER_READ_AT..]);
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, gone, out);
    code.extend_from_slice(&[0x31, 0xC0]); // xor eax,eax
    code.extend_from_slice(&jump(none));
    code
}

/// Which vehicle a person is getting into (title+2146630, behind `IS_PED_GETTING_INTO_A_VEHICLE`
/// and `GET_VEHICLE_PED_IS_ENTERING`) looks up the person's record of tasks by their handle and
/// reads its list at +650h without looking. Some people of the street have no such record: a read
/// of 650h at title+2146676 (2026-12-23, seconds after joining a server with shared streets).
/// Without a record or a list there is no getting-in task: the function's own answer for a person
/// getting into nothing.
///
/// `mov rcx,[rax+650h]; mov edx,9Dh`, then the call of the task's lookup.
pub(super) const ENTERING_AT: usize = 0x214_6676;
pub(super) const ENTERING_BYTES: [u8; 17] = [
    0x48, 0x8B, 0x88, 0x50, 6, 0, 0, 0xBA, 0x9D, 0, 0, 0, 0xE8, 0xB9, 0x83, 0xDF, 2,
];
/// How many of [`ENTERING_BYTES`] read the list.
const ENTERING_LIST_LEN: usize = 7;
/// How many of [`ENTERING_BYTES`] come before the call.
const ENTERING_CALL_AT: usize = 12;
/// The task's lookup in a list that [`ENTERING_BYTES`] calls.
pub(super) const ENTERING_LOOKUP: usize = 0x4F3_EA40;
/// Where the function goes when the lookup finds nothing: its frame given back, its answer empty
/// since its start.
pub(super) const ENTERING_NOTHING: usize = 0x214_668C;
/// `add rsp,20h; pop rbx; pop rdi; pop rsi; ret`.
pub(super) const ENTERING_NOTHING_BYTES: [u8; 8] = [0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3];

/// [`ENTERING_AT`]: no record or no list is as no getting-in task.
pub(super) fn entering(resume: usize, nothing: usize, lookup: usize) -> Vec<u8> {
    let mut code = vec![0x48, 0x85, 0xC0]; // test rax,rax
    let no_record = conditional(&mut code, 0x84);
    code.extend_from_slice(&ENTERING_BYTES[..ENTERING_LIST_LEN]);
    code.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx,rcx
    let no_list = conditional(&mut code, 0x84);
    code.extend_from_slice(&ENTERING_BYTES[ENTERING_LIST_LEN..ENTERING_CALL_AT]);
    code.extend_from_slice(&call(lookup));
    code.extend_from_slice(&jump(resume));
    let out = code.len();
    near_target(&mut code, no_record, out);
    near_target(&mut code, no_list, out);
    code.extend_from_slice(&jump(nothing));
    code
}

/// An object's update (title+821290, called from 34 places) checks the object's own handle
/// (+18h) against its pool at its start, works on the object, and at its end looks the handle up
/// again to mark it, without looking: the pool's page may be gone by then (a read of 28h at
/// title+821440), and a handle of another generation gives no object and a write at ECh. Both now
/// take the update's own way for a handle that isn't there (its end, with nothing marked).
///
/// From `mov rdx,[rdi+rdx*8]` (the page) to `or dword [rdx+0ECh],2` (the mark).
pub(super) const HANDLE_AT: usize = 0x82_1437;
pub(super) const HANDLE_BYTES: [u8; 58] = [
    0x48, 0x8B, 0x14, 0xD7, 0x25, 0xFF, 0xFF, 1, 0, 0x4C, 0x8B, 0x42, 0x28, 0x44, 0x8B, 0x52, 0x30,
    0x45, 0x8B, 0x04, 0x80, 0x0F, 0xAF, 0x42, 0x08, 0x48, 0x03, 0x02, 0x31, 0xD2, 0xC4, 0x42, 0x30,
    0xF7, 0xC8, 0x45, 0x21, 0xD0, 0x45, 0x31, 0xD0, 0x44, 0x31, 0xC9, 0x44, 0x09, 0xC1, 0x48, 0x0F,
    0x44, 0xD0, 0x83, 0x8A, 0xEC, 0, 0, 0, 2,
];
/// Where the page's read ends in [`HANDLE_BYTES`].
const HANDLE_PAGE_END: usize = 4;
/// Where the mark is (`or dword [rdx+0ECh],2`), the last of them.
const HANDLE_MARK: usize = 51;
/// The update's end (`add rsp,48h; pop rbx; pop rdi; pop rsi; pop r14; ret`), where it goes at
/// its start for a handle that isn't there.
pub(super) const HANDLE_END: usize = 0x82_1471;
pub(super) const HANDLE_END_BYTES: [u8; 10] =
    [0x48, 0x83, 0xC4, 0x48, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0xC3];

/// [`HANDLE_AT`]: no page, or no object for the handle, goes to `end` unmarked.
pub(super) fn handle(end: usize) -> Vec<u8> {
    let mut code = HANDLE_BYTES[..HANDLE_PAGE_END].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xD2]); // test rdx,rdx
    let no_page = conditional(&mut code, 0x84);
    code.extend_from_slice(&HANDLE_BYTES[HANDLE_PAGE_END..HANDLE_MARK]);
    code.extend_from_slice(&[0x48, 0x85, 0xD2]); // test rdx,rdx
    let no_object = conditional(&mut code, 0x84);
    code.extend_from_slice(&HANDLE_BYTES[HANDLE_MARK..]);
    code.extend_from_slice(&jump(end));
    let gone = code.len();
    for branch in [no_page, no_object] {
        near_target(&mut code, branch, gone);
    }
    code.extend_from_slice(&jump(end));
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_and_its_twin_are_the_same_code_but_their_branch() {
        assert_eq!(TASK_BYTES[..9], TWIN_BYTES[..9]);
        assert_eq!(TASK_BYTES[TASK_READ_AT..], TWIN_BYTES[TASK_READ_AT..]);
        assert_eq!(TASK_BYTES[7..9], [0x0F, 0x84]);
    }

    #[test]
    fn the_handle_mark_is_the_last_of_its_bytes() {
        assert_eq!(HANDLE_BYTES[HANDLE_MARK..HANDLE_MARK + 2], [0x83, 0x8A]);
        assert_eq!(HANDLE_BYTES.len(), HANDLE_MARK + 7);
        // The update's end follows the mark at once.
        assert_eq!(HANDLE_AT + HANDLE_BYTES.len(), HANDLE_END);
    }

    #[test]
    fn a_held_lock_is_tried_then_taken_over() {
        let code = serial(&OWNER_READ_BYTES, 0x1000, 0x2000, 0x3000);
        assert!(code.ends_with(&jump(0x1000)));
        assert!(
            code.windows(OWNER_READ_BYTES.len())
                .any(|bytes| bytes == OWNER_READ_BYTES)
        );
    }
}
