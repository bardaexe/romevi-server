// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The one queue every storage job of the game goes through: the second lock on the player's story
//! while they are on a server, behind the three calls of [`super`].
//!
//! `+0x58E20F0` (a jump) puts a job into the queue: [`PUSH`]. It marks the job as queued and answers 1, or,
//! when all 24 places are taken, marks it as turned away and answers 0. A job is an object with its state
//! at `+0x8` and its kind at `+0xC`. The kinds that write a story are the pause menu's save (0xB), the
//! scripts' (0xC) and the game's own (0x10); a load is 0xA, and the snapshots in memory are 0x16 to 0x19.
//! The kinds were read where the jobs are made (`+0x28723E0`) and in a running game's memory, where the
//! four objects below had exactly these.
//!
//! While the saves are held back ([`super::refused`]) a job of those three kinds is answered as with a full
//! queue, whoever starts it. Every other job goes on. What kinds came is counted for the log ([`news`]).

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::callhook;
use crate::image::Image;

/// Puts a job (`rcx`) into the queue; its answer is in `eax`.
pub const PUSH: u64 = 0x1BF_A970;
/// Its first whole instructions: `push rsi; push rdi; sub rsp, 28h`.
pub const PUSH_ENTRY: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28];
/// What follows them: `mov rdi, rcx`.
pub const AFTER_ENTRY: [u8; 3] = [0x48, 0x89, 0xCF];

/// In a job: its state and its kind.
const STATE: usize = 0x8;
const KIND: usize = 0xC;
/// A job's state while it waits or runs, and once the queue had no room for it.
const QUEUED: u32 = 1;
const TURNED_AWAY: u32 = 2;
/// The answer for a job that was not taken.
const NOT_TAKEN: u64 = 0;

/// The kinds of job that write a story to the player's storage.
const MENU_SAVE: u32 = 0xB;
const SCRIPT_SAVE: u32 = 0xC;
const AUTO_SAVE: u32 = 0x10;

/// The jobs of these kinds: the objects themselves, and where the script save's address is.
const AUTO_SAVE_JOB: u64 = 0x78B_2688;
const MENU_SAVE_JOB: u64 = 0x78C_B768;
const SCRIPT_SAVE_JOB_AT: u64 = 0x78B_2680;

/// The kinds counted: the highest known is 0x19.
const KINDS: usize = 32;
/// How many jobs of each kind came, and how many of them the log was told of.
static CAME: [AtomicU32; KINDS] = [const { AtomicU32::new(0) }; KINDS];
static TOLD: [AtomicU32; KINDS] = [const { AtomicU32::new(0) }; KINDS];
/// Where the game's own function goes on; 0 before [`install`].
static NEXT: AtomicUsize = AtomicUsize::new(0);

/// Whether a job of `kind` writes a story.
fn writes_a_story(kind: u32) -> bool {
    matches!(kind, MENU_SAVE | SCRIPT_SAVE | AUTO_SAVE)
}

/// What runs in place of the game's function. It allocates nothing and takes no lock.
extern "C" fn push(job: usize) -> u64 {
    if job != 0 {
        // SAFETY: the job the game puts into its queue, whose state its own function writes next.
        let kind = unsafe { *((job + KIND) as *const u32) };
        if let Some(came) = CAME.get(kind as usize) {
            came.fetch_add(1, Ordering::Relaxed);
        }
        if writes_a_story(kind) && super::refused() {
            // SAFETY: as above; what the game's function writes for a job it does not take.
            unsafe { *((job + STATE) as *mut u32) = TURNED_AWAY };
            return NOT_TAKEN;
        }
    }
    let next = NEXT.load(Ordering::Acquire);
    // SAFETY: set to what goes on into the game's function before its entry was changed, with the
    // caller's own argument.
    let next: extern "C" fn(usize) -> u64 = unsafe { std::mem::transmute(next) };
    next(job)
}

/// Take the queue's entry. Only while patches may be placed (`crate::guards::live`); once.
pub fn install(image: &Image) -> Result<(), String> {
    let entry = image.at(PUSH);
    if image.read(entry + PUSH_ENTRY.len() as u64) != Some(AFTER_ENTRY) {
        return Err("the queue of the saves is not where it is expected".into());
    }
    // SAFETY: the function's own entry, checked here and by the detour; the replacement takes its one
    // argument and gives its answer, and lives as long as the framework.
    unsafe {
        callhook::chain_detour(
            entry as usize,
            &PUSH_ENTRY,
            push as *const () as usize,
            &NEXT,
        )
    }
    .map(|_| ())
    .map_err(|error| error.to_string())
}

/// Whether every job passes [`push`] now: it was put in, and the game's own first bytes are not back.
pub(super) fn watched(image: &Image) -> bool {
    let entry = image.read::<{ PUSH_ENTRY.len() }>(image.at(PUSH));
    NEXT.load(Ordering::Acquire) != 0 && entry.is_some_and(|entry| entry != PUSH_ENTRY)
}

/// Whether one of the three jobs that write a story waits or runs; none when that cannot be read.
pub(super) fn under_way(image: &Image) -> Option<bool> {
    let script_save = image.read_u64(image.at(SCRIPT_SAVE_JOB_AT))?;
    let jobs = [
        image.at(AUTO_SAVE_JOB),
        image.at(MENU_SAVE_JOB),
        script_save,
    ];
    jobs.into_iter()
        .map(|job| Some(image.read_u32(job + STATE as u64)? == QUEUED))
        .try_fold(false, |any, one| Some(any | one?))
}

/// The kinds of job that came since the last call, each with how many, for the log.
pub fn news() -> Vec<(u32, u32)> {
    CAME.iter()
        .zip(&TOLD)
        .enumerate()
        .filter_map(|(kind, (came, told))| {
            let came = came.load(Ordering::Relaxed);
            let new = came.wrapping_sub(told.swap(came, Ordering::Relaxed));
            (new > 0).then_some((kind as u32, new))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_writes_a_story_and_a_load_or_a_snapshot_does_not() {
        for kind in [0xB, 0xC, 0x10] {
            assert!(writes_a_story(kind), "{kind:#x}");
        }
        for kind in [0, 0xA, 0xF, 0x11, 0x16, 0x17, 0x18, 0x19] {
            assert!(!writes_a_story(kind), "{kind:#x}");
        }
    }

    /// The game's function, for a queue with room.
    extern "C" fn takes(_job: usize) -> u64 {
        1
    }

    #[test]
    fn jobs_pass_and_are_counted_while_nothing_is_held_back() {
        #[repr(C)]
        struct Job {
            table: u64,
            state: u32,
            kind: u32,
        }
        /// A kind no other test counts.
        const COUNTED: u32 = 0x1D;
        NEXT.store(takes as *const () as usize, Ordering::Release);
        let job = |kind| Job {
            table: 0,
            state: 0,
            kind,
        };
        let one = job(COUNTED);
        assert_eq!(push(&raw const one as usize), 1);
        // The calls are not replaced in a test: nothing is held back.
        let save = job(AUTO_SAVE);
        assert_eq!(push(&raw const save as usize), 1);
        assert_eq!(push(0), 1, "no job is the game's own to refuse");
        assert!(news().contains(&(COUNTED, 1)));
        assert!(!news().iter().any(|(kind, _)| *kind == COUNTED));
        NEXT.store(0, Ordering::Release);
    }
}
