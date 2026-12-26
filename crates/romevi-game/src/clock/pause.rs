// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/live_pause.rs`. Changed by the ROME VI contributors, 2026: the title is the
// image ROME VI attached and its code is read with that image's read; when to refuse is the
// framework's (`romevi-client`) to say, and the calls noted are handed to it for the log
// instead of logged here; the console command is left out.

//! The world keeps running behind the pause menu and the map while on a server, as it does in
//! other online games: traffic drives on, other players move, and the cars and people this
//! game looks after for everyone keep going.
//!
//! The title stops its clock while anyone holds a pause token of kind 1 (counted at
//! title+0x74462F0 each update into bit 1 of title+0x7446278, which its "paused" test reads in
//! some 470 places). Tokens come from title+0x22269B0(kind), which returns the token for its
//! caller to keep and give back later (which does nothing with none). Traced 2026-12-13: the
//! pause menu takes one from title+0x2356A54 (kept at +0B8h in its object), the map from
//! title+0x5EA9ABB; both ask again while they hold none. The token function's start is hooked:
//! while on a server, those two are refused (no token), so the clock never stops for them.
//! Every call is noted with its caller and kind, for the log.
//!
//! The framework can be replaced while the game runs. The hook stays, and keeps reading the
//! page the copy before made, so a new copy finds that page in the hook and goes on with it; a
//! copy unloading clears its answer, so the menus pause as usual if none comes back.

use std::sync::atomic::{AtomicUsize, Ordering};

use crate::guards::code::{jump, jump_from, jump_target, land};
use crate::guards::patch::Read;
use crate::guards::place::{self, code};

/// A pause token is taken (`push rsi; push rdi; push rbx; sub rsp,30h; mov
/// ebx,ecx; lea rcx,[7446280h]`); the function goes on at +16.
pub(super) const TOKEN_AT: usize = 0x222_69B0;
pub(super) const TOKEN_EXPECT: [u8; 16] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x89, 0xCB, 0x48, 0x8D, 0x0D, 0xC0, 0xF8, 0x21, 0x05,
];
/// The tokens' lock, the address that `lea` takes.
pub(super) const TOKEN_LOCK: usize = 0x744_6280;
/// Where the pause menu's and the map's calls return to.
pub(super) const REFUSED: [usize; 2] = [0x235_6A59, 0x5EA_9AC0];

/// Calls kept in the notes.
const KEPT: usize = 16;
/// In the notes' page: the count of calls noted, the count of slots taken,
/// then the last calls.
const RING: usize = 0;
/// The byte that says to refuse the menus' tokens.
const KEEP: usize = 0x800;
/// A refused call's mark, in the top byte with the kind.
const REFUSED_MARK: u64 = 1 << 63;
/// A note's caller: its low 56 bits. Its kind is the 7 bits above, then [`REFUSED_MARK`].
const CALLER_BITS: u64 = 0x00FF_FFFF_FFFF_FFFF;
const KIND_SHIFT: u32 = 56;
const KIND_BITS: u64 = 0x7F;
/// The notes' page: one page of memory of its own.
const PAGE: usize = 4096;
/// A caller this far past the title's base is shown as an address, not a title offset.
const TITLE_SPAN: usize = 0x1000_0000;
/// In the stub, where `mov rdx, ring` keeps its 8-byte address.
const RING_IMMEDIATE_AT: usize = 2;

/// The page the hook writes its notes to and reads `KEEP` from (0 before it is in).
pub(super) static NOTES: AtomicUsize = AtomicUsize::new(0);
/// Calls handed to the log so far.
static LOGGED: AtomicUsize = AtomicUsize::new(0);

/// The hook's code. Notes the caller with the token's kind (`cl`) in its
/// top byte. Then, if the byte at `keep` is set and the caller is one of
/// `refused`, marks the note and returns no token; otherwise runs the
/// function's own first instructions and goes on into it at `back`. At a
/// function's entry only `rcx` (the kind) is the caller's to keep, so
/// `rax`, `rdx` and `r8` to `r11` are used freely.
pub(super) fn token_stub(
    ring: usize,
    keep: usize,
    refused: [usize; 2],
    lock: usize,
    back: usize,
) -> Vec<u8> {
    let imm = |s: &mut Vec<u8>, v: usize| s.extend_from_slice(&(v as u64).to_le_bytes());
    let mut s = Vec::new();
    s.extend_from_slice(&[0x48, 0xBA]); // mov rdx, ring
    imm(&mut s, ring);
    s.extend_from_slice(&[0xB8, 0x01, 0x00, 0x00, 0x00]); // mov eax, 1
    s.extend_from_slice(&[0xF0, 0x0F, 0xC1, 0x42, 0x04]); // lock xadd [rdx+4], eax: a slot
    s.extend_from_slice(&[0x83, 0xE0, (KEPT - 1) as u8]); // and eax, KEPT - 1
    s.extend_from_slice(&[0x4C, 0x8B, 0x04, 0x24]); // mov r8, [rsp]: the caller
    s.extend_from_slice(&[0x4C, 0x0F, 0xB6, 0xC9]); // movzx r9, cl: the kind
    s.extend_from_slice(&[0x49, 0xC1, 0xE1, 0x38]); // shl r9, 56
    s.extend_from_slice(&[0x4D, 0x09, 0xC8]); // or r8, r9
    s.extend_from_slice(&[0x49, 0xBA]); // mov r10, keep
    imm(&mut s, keep);
    s.extend_from_slice(&[0x41, 0x80, 0x3A, 0x00]); // cmp byte [r10], 0
    let to_go = jump_from(&mut s, 0x74); // je go
    s.extend_from_slice(&[0x4C, 0x8B, 0x0C, 0x24]); // mov r9, [rsp]
    s.extend_from_slice(&[0x49, 0xBB]); // mov r11, refused[0]
    imm(&mut s, refused[0]);
    s.extend_from_slice(&[0x4D, 0x39, 0xD9]); // cmp r9, r11
    let to_refuse = jump_from(&mut s, 0x74); // je refuse
    s.extend_from_slice(&[0x49, 0xBB]); // mov r11, refused[1]
    imm(&mut s, refused[1]);
    s.extend_from_slice(&[0x4D, 0x39, 0xD9]); // cmp r9, r11
    let to_go_too = jump_from(&mut s, 0x75); // jne go
    land(&mut s, to_refuse); // refuse:
    s.extend_from_slice(&[0x49, 0x0F, 0xBA, 0xE8, 0x3F]); // bts r8, 63: refused
    s.extend_from_slice(&[0x4C, 0x89, 0x44, 0xC2, 0x08]); // mov [rdx+rax*8+8], r8
    s.extend_from_slice(&[0xF0, 0xFF, 0x02]); // lock inc dword [rdx]: noted
    s.extend_from_slice(&[0x31, 0xC0]); // xor eax, eax: no token
    s.push(0xC3); // ret
    land(&mut s, to_go); // go:
    land(&mut s, to_go_too);
    s.extend_from_slice(&[0x4C, 0x89, 0x44, 0xC2, 0x08]); // mov [rdx+rax*8+8], r8
    s.extend_from_slice(&[0xF0, 0xFF, 0x02]); // lock inc dword [rdx]: noted
    s.extend_from_slice(&[0x56, 0x57, 0x53]); // push rsi; push rdi; push rbx
    s.extend_from_slice(&[0x48, 0x83, 0xEC, 0x30]); // sub rsp, 30h
    s.extend_from_slice(&[0x89, 0xCB]); // mov ebx, ecx
    s.extend_from_slice(&[0x48, 0xB9]); // mov rcx, lock
    imm(&mut s, lock);
    s.extend_from_slice(&jump(back));
    s
}

/// The page of the hook at `at`, if it is this one: a jump to code that is
/// the stub made for that page. After a reload it is the copy before's.
pub(super) fn ours(
    read: Read<'_>,
    at: usize,
    refused: [usize; 2],
    lock: usize,
    back: usize,
) -> Option<usize> {
    let stub = jump_target(&code(read, at, crate::guards::code::JUMP_LEN))?;
    let immediate = code(read, stub + RING_IMMEDIATE_AT, size_of::<u64>());
    let ring = u64::from_le_bytes(immediate.try_into().ok()?) as usize;
    let page = ring.checked_sub(RING)?;
    let want = token_stub(page + RING, page.checked_add(KEEP)?, refused, lock, back);
    (code(read, stub, want.len()) == want && code(read, page, PAGE).len() == PAGE).then_some(page)
}

/// Puts the hook in at `at`, or finds the one a copy before this left in:
/// the page it reads, and whether it was put in now; or why there is none.
pub(super) fn hook(
    read: Read<'_>,
    at: usize,
    expect: &[u8],
    refused: [usize; 2],
    lock: usize,
    back: usize,
) -> Result<(usize, bool), String> {
    if let Some(page) = ours(read, at, refused, lock, back) {
        return Ok((page, false));
    }
    if jump_target(&code(read, at, crate::guards::code::JUMP_LEN)).is_some() {
        return Err("another hook is in there".into());
    }
    let page = super::os::page();
    if page == 0 {
        return Err("no memory for the hook".into());
    }
    let stub = token_stub(page + RING, page + KEEP, refused, lock, back);
    let put = place::install(read, at, expect, expect.len(), &stub);
    // Only a hook that reads this page counts as in.
    match ours(read, at, refused, lock, back) {
        Some(found) if found == page => Ok((page, true)),
        // A failed readback cannot prove the stub was never published.
        // Retain its page for the process even if installation failed.
        _ => Err(format!("cannot verify the pause hook ({put})")),
    }
}

/// Puts the hook in, once, in the title at `base`: whether it was put in now (or found from
/// before a reload), or why it is not in.
pub(super) fn start(read: Read<'_>, base: usize) -> Result<bool, String> {
    let (page, new) = hook(
        read,
        base + TOKEN_AT,
        &TOKEN_EXPECT,
        REFUSED.map(|at| base + at),
        base + TOKEN_LOCK,
        base + TOKEN_AT + TOKEN_EXPECT.len(),
    )?;
    // Calls from before a reload were logged by the copy before.
    LOGGED.store(noted(page), Ordering::Relaxed);
    NOTES.store(page, Ordering::Release);
    Ok(new)
}

/// On unload: the menus pause as usual, unless a new copy says otherwise.
pub(super) fn stop() {
    let page = NOTES.swap(0, Ordering::AcqRel);
    if page != 0 {
        refuse(page, false);
    }
}

/// Whether the hook is in.
pub(super) fn active() -> bool {
    NOTES.load(Ordering::Acquire) != 0
}

/// Says whether the hook refuses the menus' tokens.
pub(super) fn keep_running(on: bool) {
    let page = NOTES.load(Ordering::Acquire);
    if page != 0 {
        refuse(page, on);
    }
}

/// Sets whether the hook refuses the menus' tokens.
pub(super) fn refuse(page: usize, on: bool) {
    // SAFETY: a byte of the hook's page, which stays; the hook only reads it.
    unsafe { std::ptr::write_volatile((page + KEEP) as *mut u8, on as u8) };
}

/// The calls the hook has noted.
pub(super) fn noted(page: usize) -> usize {
    // SAFETY: the hook's page, which stays.
    unsafe { std::ptr::read_volatile((page + RING) as *const u32) as usize }
}

/// The calls the hook noted, latest first, as title offsets where they are
/// in the title, with the kind and whether they were refused; and how many
/// calls there were in all.
///
/// # Safety
/// `ring` is the start of a ring as the hook writes it: a count, then [`KEPT`] notes.
pub(super) unsafe fn callers(ring: usize, base: usize) -> (u32, Vec<String>) {
    // SAFETY: the caller's ring; the hook only adds to it.
    let count = unsafe { std::ptr::read_volatile(ring as *const u32) };
    let seen = (count as usize).min(KEPT);
    let named = (0..seen)
        .filter_map(|back| {
            let slot = (count as usize + KEPT - 1 - back) % KEPT;
            // SAFETY: as above, inside the ring.
            let noted = unsafe { std::ptr::read_volatile((ring + 8 + slot * 8) as *const u64) };
            // A slot taken by a call on another thread, not noted yet.
            if noted == 0 {
                return None;
            }
            let at = (noted & CALLER_BITS) as usize;
            let kind = (noted >> KIND_SHIFT) & KIND_BITS;
            let at = match at.checked_sub(base) {
                Some(offset) if offset < TITLE_SPAN => format!("title+{offset:#x}"),
                _ => format!("{at:#x}"),
            };
            let refused = if noted & REFUSED_MARK != 0 {
                ", refused"
            } else {
                ""
            };
            Some(format!("{at} (kind {kind}{refused})"))
        })
        .collect();
    (count, named)
}

/// The calls noted since the last time this was asked, oldest first, each as
/// `title+0x… (kind N)` and `, refused` inside the brackets when it was.
pub(super) fn new_calls(base: usize) -> Vec<String> {
    let page = NOTES.load(Ordering::Acquire);
    if page == 0 {
        return Vec::new();
    }
    let count = noted(page);
    let logged = LOGGED.swap(count, Ordering::Relaxed);
    if count == logged {
        return Vec::new();
    }
    // SAFETY: the hook's page, which stays; its ring starts at `RING`.
    let (_, by) = unsafe { callers(page + RING, base) };
    let new = count.wrapping_sub(logged).min(by.len());
    by[..new].iter().rev().cloned().collect()
}

/// Calls [`asked`] has looked at so far.
static LOOKED: AtomicUsize = AtomicUsize::new(0);

/// Whether a menu asked for a token since the last time this was asked and was refused: it is
/// open, and asks again each time it updates while it holds none.
pub(super) fn asked() -> bool {
    let page = NOTES.load(Ordering::Acquire);
    if page == 0 {
        return false;
    }
    let count = noted(page);
    let looked = LOOKED.swap(count, Ordering::AcqRel);
    // SAFETY: the hook's page, which stays; its ring starts at `RING`.
    unsafe { refused_since(page + RING, count, looked) }
}

/// Whether one of the calls after the first `looked` of `count` was refused; of more than the
/// ring keeps, the last [`KEPT`].
///
/// # Safety
/// `ring` is the start of a ring as the hook writes it: a count, then [`KEPT`] notes.
pub(super) unsafe fn refused_since(ring: usize, count: usize, looked: usize) -> bool {
    let new = (count as u32).wrapping_sub(looked as u32) as usize;
    (0..new.min(KEPT)).any(|back| {
        let slot = (count + KEPT - 1 - back) % KEPT;
        // SAFETY: the caller's ring; the hook only adds to it.
        let noted = unsafe { std::ptr::read_volatile((ring + 8 + slot * 8) as *const u64) };
        noted & REFUSED_MARK != 0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ring as the hook leaves it after `calls`, each refused or not.
    fn ring(calls: &[bool]) -> [u64; 1 + KEPT] {
        let mut ring = [0; 1 + KEPT];
        ring[0] = calls.len() as u64;
        for (index, &refused) in calls.iter().enumerate() {
            ring[1 + index % KEPT] = if refused { 1 | REFUSED_MARK } else { 1 };
        }
        ring
    }

    fn since(calls: &[bool], looked: usize) -> bool {
        // SAFETY: a ring of our own, as the hook writes it.
        unsafe { refused_since(ring(calls).as_ptr() as usize, calls.len(), looked) }
    }

    #[test]
    fn only_a_refused_call_not_looked_at_yet_counts() {
        assert!(!since(&[], 0));
        assert!(since(&[true], 0));
        assert!(!since(&[true], 1), "looked at already");
        assert!(since(&[true, false], 0), "another call after it");
        assert!(!since(&[true, false], 1), "only the other is new");
        let mut many = [false; KEPT + 3];
        many[0] = true;
        assert!(!since(&many, 0), "no longer kept");
        many[KEPT + 2] = true;
        assert!(since(&many, KEPT), "in the ring's next round");
    }
}
