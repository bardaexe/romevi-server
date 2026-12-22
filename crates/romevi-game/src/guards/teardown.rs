// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 0f6b34fe (its pull
// request 1568, carrying TideOPL's guards of its pull request 945): `mods/sixm/src/crashfix.rs`
// (`TEARDOWN_*`, `OWNER_MATCH_*`, `teardown_set`, `teardown_clear`, `owner_match` and their
// tests). Changed by the ROME VI contributors, 2026: the stubs count nothing, their short
// branches are set with `jump_from` and `land`, and each site goes in through the installer's
// list (`sites.rs`), on its own.

//! Guards for a person's task teardown, which reads the task's owner (`[task+20h]`) with no
//! check. The teardown (title+0x20EAF0, reached by a task's abort, `SET_ENTITY_COORDS` and a
//! person's or part's destruction) writes a link at `[owner+88h]` on entry and clears it on exit;
//! a second branch asks each listener whether the owner is theirs. Seen 2026-12-19 on another
//! player's copy seated in a car (a write of 88h at title+0x50E0BEB, the owner 0) and on
//! 2026-12-20 (a read at title+0x4E6E536, the owner 0). The original code always faulted at its
//! first use of a missing owner, so taking a way out changes nothing on a path that worked.
//! Position independent.

use super::code::{call, jump, jump_from, land};

/// Site 1: `mov rcx,[rdx+20h]; mov rsi,rdx; lea rdx,[rdi+28h]; call title+50E0BE0` (the link
/// set). With no owner the stub returns from the teardown: the rest of it reads the same owner
/// again by other ways; what is left undone is telling the parent about a task already without
/// an owner.
pub(super) const SET_AT: usize = 0x20_EAFE;
pub(super) const SET_BYTES: [u8; 16] = [
    0x48, 0x8B, 0x4A, 0x20, 0x48, 0x89, 0xD6, 0x48, 0x8D, 0x57, 0x28, 0xE8, 0xD2, 0x20, 0xED, 0x04,
];
/// The teardown's prologue, which the early return of site 1 undoes.
pub(super) const ENTRY_AT: usize = 0x20_EAF0;
/// `push r15; push r14; push rsi; push rdi; push rbx; sub rsp,20h; mov rdi,rcx`.
pub(super) const ENTRY_BYTES: [u8; 14] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCF,
];
/// `add rsp,20h; pop rbx; pop rdi; pop rsi; pop r14; pop r15; ret`: [`ENTRY_BYTES`] undone.
const RETURN: [u8; 12] = [
    0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0x41, 0x5F, 0xC3,
];
/// The link set site 1 calls.
pub(super) const SET_HELPER: usize = 0x50E_0BE0;
/// `lea rax,[rdx+8]; test rdx,rdx; cmove rax,rdx; mov [rcx+88h],rax; ret`.
pub(super) const SET_HELPER_BYTES: [u8; 19] = [
    0x48, 0x8D, 0x42, 0x08, 0x48, 0x85, 0xD2, 0x48, 0x0F, 0x44, 0xC2, 0x48, 0x89, 0x81, 0x88, 0x00,
    0x00, 0x00, 0xC3,
];

/// Site 2 (also the exact target of a `je` at title+0x20EBD7): `mov rcx,[rsi+20h]; add rsp,20h;
/// pop rbx; pop rdi; pop rsi; pop r14; pop r15; jmp title+50E0BD0` (the link cleared).
pub(super) const CLEAR_AT: usize = 0x20_EB98;
pub(super) const CLEAR_BYTES: [u8; 20] = [
    0x48, 0x8B, 0x4E, 0x20, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0x41, 0x5F, 0xE9,
    0x24, 0x20, 0xED, 0x04,
];
/// How many of [`CLEAR_BYTES`] come before the tail jump: the owner read and the epilogue.
const CLEAR_EPILOGUE_LEN: usize = 15;
/// The link clear site 2 jumps to.
pub(super) const CLEAR_HELPER: usize = 0x50E_0BD0;
/// `mov qword [rcx+88h],0; ret`.
pub(super) const CLEAR_HELPER_BYTES: [u8; 12] = [
    0x48, 0xC7, 0x81, 0x88, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC3,
];

/// Site 3, the other teardown branch: title+0x5301FC0 hands the task's owner to each listener,
/// and two kinds of listener ask this function whether they match. It passes the owner (R8) on
/// to title+0x519FAE0, which reads `[r8+78h]`. The whole 40-byte function is replaced by the
/// same code with a check on R8: no owner answers "no match", as a missing listener does.
pub(super) const OWNER_MATCH_AT: usize = 0x530_2110;
/// `push rsi; sub rsp,20h; test rdx,rdx; je no; mov sil,1; test rcx,rcx; je done; mov rdx,r8;
/// call title+519FAE0; test al,al; jne done; no: xor esi,esi; done: mov eax,esi; add rsp,20h;
/// pop rsi; ret`.
pub(super) const OWNER_MATCH_BYTES: [u8; 40] = [
    0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x85, 0xD2, 0x74, 0x14, 0x40, 0xB6, 0x01, 0x48, 0x85, 0xC9,
    0x74, 0x0E, 0x4C, 0x89, 0xC2, 0xE8, 0xB6, 0xD9, 0xE9, 0xFF, 0x84, 0xC0, 0x75, 0x02, 0x31, 0xF6,
    0x89, 0xF0, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3,
];
/// The listener's match [`OWNER_MATCH_BYTES`] calls.
pub(super) const OWNER_MATCH_CALLEE: usize = 0x519_FAE0;

/// Site 1: `rsi = rdx`, `rcx = [rdx+20h]`, and the link set with `rdx = [rdi+28h]` only for an
/// owner, then on at `resume`; with none, a return from the teardown.
pub(super) fn set(resume: usize, helper: usize) -> Vec<u8> {
    let mut code = vec![
        0x48, 0x89, 0xD6, // mov rsi,rdx
        0x48, 0x8B, 0x4A, 0x20, // mov rcx,[rdx+20h]
        0x48, 0x85, 0xC9, // test rcx,rcx
    ];
    let none = jump_from(&mut code, 0x74);
    code.extend_from_slice(&[0x48, 0x8D, 0x57, 0x28]); // lea rdx,[rdi+28h]
    code.extend_from_slice(&call(helper));
    code.extend_from_slice(&jump(resume));
    land(&mut code, none);
    code.extend_from_slice(&RETURN);
    code
}

/// Site 2: the title's owner read and epilogue, then the link clear only for an owner; with
/// none, a return.
pub(super) fn clear(helper: usize) -> Vec<u8> {
    let mut code = CLEAR_BYTES[..CLEAR_EPILOGUE_LEN].to_vec();
    code.extend_from_slice(&[0x48, 0x85, 0xC9]); // test rcx,rcx
    let none = jump_from(&mut code, 0x74);
    code.extend_from_slice(&jump(helper));
    land(&mut code, none);
    code.push(0xC3); // ret
    code
}

/// Site 3: [`OWNER_MATCH_BYTES`] with `test r8,r8` before the call; no owner answers 0.
pub(super) fn owner_match(callee: usize) -> Vec<u8> {
    let mut code = vec![
        0x56, // push rsi
        0x48, 0x83, 0xEC, 0x20, // sub rsp,20h
        0x48, 0x85, 0xD2, // test rdx,rdx
    ];
    let no_listener = jump_from(&mut code, 0x74);
    code.extend_from_slice(&[0x40, 0xB6, 0x01, 0x48, 0x85, 0xC9]); // mov sil,1; test rcx,rcx
    let no_other = jump_from(&mut code, 0x74);
    code.extend_from_slice(&[0x4D, 0x85, 0xC0]); // test r8,r8
    let no_owner = jump_from(&mut code, 0x74);
    code.extend_from_slice(&[0x4C, 0x89, 0xC2]); // mov rdx,r8
    code.extend_from_slice(&call(callee));
    code.extend_from_slice(&[0x84, 0xC0]); // test al,al
    let matched = jump_from(&mut code, 0x75);
    land(&mut code, no_listener);
    land(&mut code, no_owner);
    code.extend_from_slice(&[0x31, 0xF6]); // xor esi,esi
    land(&mut code, no_other);
    land(&mut code, matched);
    code.extend_from_slice(&[0x89, 0xF0, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]); // mov eax,esi; add rsp,20h; pop rsi; ret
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
    fn the_sites_lead_to_the_helpers_the_stubs_call() {
        assert_eq!(
            reached(SET_AT + SET_BYTES.len(), &SET_BYTES[12..]),
            SET_HELPER
        );
        assert_eq!(
            reached(CLEAR_AT + CLEAR_BYTES.len(), &CLEAR_BYTES[16..]),
            CLEAR_HELPER
        );
        let call_end = OWNER_MATCH_AT + 26;
        assert_eq!(
            reached(call_end, &OWNER_MATCH_BYTES[22..26]),
            OWNER_MATCH_CALLEE
        );
    }

    #[test]
    fn the_early_return_undoes_exactly_the_checked_prologue() {
        assert_eq!(ENTRY_AT + ENTRY_BYTES.len(), SET_AT);
        assert_eq!(ENTRY_BYTES[7..11], [0x48, 0x83, 0xEC, 0x20]);
        assert_eq!(RETURN[..11], CLEAR_BYTES[4..CLEAR_EPILOGUE_LEN]);
    }

    #[test]
    fn without_an_owner_the_match_answers_no_and_never_calls() {
        let code = owner_match(0x1111_2222_3333_4444);
        // test r8,r8; jz: lands on `xor esi,esi`.
        let check = code
            .windows(3)
            .position(|bytes| bytes == [0x4D, 0x85, 0xC0])
            .expect("the owner check");
        let offset = usize::from(code[check + 4]);
        let landing = check + 5 + offset;
        assert_eq!(code[landing..landing + 2], [0x31, 0xF6]);
    }
}
