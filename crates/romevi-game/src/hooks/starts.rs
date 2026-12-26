// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Script starts by name: once free roam has begun, the game may start no script but the story's
//! own, the pause menu's Photo Mode and a street event this game may host
//! (`story::start_allowed`, `crate::script::events`).
//!
//! Every start of a script by its name hash goes through one call: `START_NEW_SCRIPT_WITH_NAME_HASH`
//! (`+0x3DDF420`) calls the worker [`WORKER`] at [`SITE`] (`E8 40 00 00 00`) with the name hash in
//! `ecx`, the boxed arguments in `rdx` and the entry key in `r8d`; the worker returns the new
//! thread's id in `eax`. The entry key says at which of the program's entries the thread begins
//! (a street event has one entry for each of its places on the map): the game looks it up in the
//! program's entries (`+0x3DEBBD0`) and starts nothing when the program has no such entry, or
//! when the boxed arguments do not fill exactly the cells that entry takes. That call is the worker's only reference in the image, so the game's
//! scripts and the framework's own start all pass here. Replaced, a refused start answers 0, the
//! value the game's scripts already treat as "no thread". Starts by delegate (`+0x3DDF3E8`) start
//! a thread of the caller's own program and are left alone.
//!
//! A program let through may start at most three times a second (`start_limit.rs`): a script
//! that restarts another in a loop fills its own call stack and ends the game. Every refusal is
//! counted per program, and one asked for over and over is told once as a restart loop.
//!
//! Installed whether or not the game hooks are on, during attach. If the runtime refuses (the
//! bytes at the site differ: another build), free roam still keeps the story out by asking each
//! new script to leave (`story::tick`), only later.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use crate::image::Image;
use crate::script::events;
use crate::story;

use super::start_limit::{Refusals, StartLimit, Told};

/// The call to the worker inside `START_NEW_SCRIPT_WITH_NAME_HASH`, and the worker.
pub const SITE: u64 = 0x3DD_F4AB;
pub const WORKER: u64 = 0x3DD_F4F0;
/// The bytes at [`SITE`]: `call rel32` to [`WORKER`].
pub const CALL: [u8; 5] = [0xE8, 0x40, 0x00, 0x00, 0x00];

/// The worker: `(name hash, boxed arguments, entry key, r9)` -> thread id. `r9` is not an
/// argument; it is passed on as it came.
type Start = unsafe extern "C" fn(u64, u64, u64, u64) -> u64;

static WORKER_AT: AtomicU64 = AtomicU64::new(0);
static REFUSED: AtomicU64 = AtomicU64::new(0);

/// The hashes refused so far (each once), and how many of them [`refused`] has handed out.
struct Refused {
    hashes: Vec<u32>,
    reported: usize,
}

static REFUSALS: Mutex<Refused> = Mutex::new(Refused {
    hashes: Vec::new(),
    reported: 0,
});

fn refusals() -> MutexGuard<'static, Refused> {
    REFUSALS.lock().unwrap_or_else(|e| e.into_inner())
}

/// How often each program may start, and each program's refusals: fixed tables, so the hook
/// allocates nothing.
struct Limits {
    starts: StartLimit,
    refusals: Refusals,
}

static LIMITS: Mutex<Limits> = Mutex::new(Limits {
    starts: StartLimit::new(),
    refusals: Refusals::new(),
});

fn limits() -> MutexGuard<'static, Limits> {
    LIMITS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `name`, which the policy allows, may start now.
fn within_limit(name: u32) -> bool {
    limits().starts.allow(name, Instant::now())
}

/// A refused start of `name`, counted for the restart loops.
fn note_refusal(name: u32) {
    limits().refusals.note(name, Instant::now());
}

/// What the limits have to tell since the last call, for the log.
pub fn told() -> Vec<Told> {
    let mut limits = limits();
    let Limits { starts, refusals } = &mut *limits;
    starts.told().chain(refusals.told()).collect()
}

/// Note a refused start: counted, and its hash kept once.
fn note(hash: u32) {
    REFUSED.fetch_add(1, Ordering::Relaxed);
    let mut refusals = refusals();
    if !refusals.hashes.contains(&hash) {
        refusals.hashes.push(hash);
    }
}

/// The hashes refused for the first time since the last call, for the log.
pub fn refused() -> Vec<u32> {
    let mut refusals = refusals();
    let new = refusals.hashes[refusals.reported..].to_vec();
    refusals.reported = refusals.hashes.len();
    new
}

/// How many starts were refused in all.
pub fn refused_count() -> u64 {
    REFUSED.load(Ordering::Relaxed)
}

/// What the call at [`SITE`] reaches instead of the worker.
extern "C" fn start_by_name(hash: u64, args: u64, entry: u64, r9: u64) -> u64 {
    // The name hash is `ecx` and the entry key `r8d`: the upper halves are not part of them.
    let (name, place) = (hash as u32, entry as u32);
    let begun = story::begun();
    // One program runs every kind of shop: only its argument says it is a gas station.
    let gas_station =
        || std::panic::catch_unwind(|| crate::gas_probe::may_start(name, args)).unwrap_or(false);
    let allowed = story::start_allowed(name, place, begun) || gas_station();
    // Only with the development probe on (`crate::probe`): every start in free roam, for the log.
    let tell = |thread: u32, allowed: bool| {
        if begun {
            let _ = std::panic::catch_unwind(|| {
                crate::probe::started(crate::probe::Start {
                    hash: name,
                    entry: place,
                    argument: args,
                    allowed,
                    thread,
                });
            });
        }
    };
    if !allowed {
        tell(0, false);
        let _ = std::panic::catch_unwind(|| {
            note(name);
            note_refusal(name);
        });
        return 0;
    }
    // The player's own story starts what it likes, as often as it likes.
    let limited = !story::left_alone();
    if limited && !std::panic::catch_unwind(|| within_limit(name)).unwrap_or(true) {
        tell(0, false);
        let _ = std::panic::catch_unwind(|| note_refusal(name));
        return 0;
    }
    let worker = WORKER_AT.load(Ordering::Acquire);
    // SAFETY: set to the game's worker before the call was replaced; it gets the caller's own
    // registers.
    let thread = unsafe {
        let worker: Start = std::mem::transmute(worker as usize);
        worker(hash, args, entry, r9)
    };
    if begun {
        let _ = std::panic::catch_unwind(|| events::started(name, place, thread as u32));
    }
    tell(thread as u32, true);
    thread
}

/// Replace the call. Only while patches may be placed (`crate::guards::live`); once. Returns the
/// runtime's code (0: replaced), or -1 without asking the runtime when the bytes at the site are
/// not [`CALL`].
pub fn install(image: &Image) -> i32 {
    if image.read::<{ CALL.len() }>(image.at(SITE)) != Some(CALL) {
        return -1;
    }
    WORKER_AT.store(image.at(WORKER), Ordering::Release);
    let host = image.host();
    // SAFETY: the runtime checks the call at the site goes to the worker; the replacement takes
    // the worker's arguments and gives its result, or 0 (no thread) for a refused start.
    unsafe {
        (host.replace)(
            image.at(SITE),
            image.at(WORKER),
            start_by_name as *const () as u64,
        )
    }
}

/// Whether the call goes to the hook now: it was put in, and the game's own bytes are not back.
pub fn installed(image: &Image) -> bool {
    WORKER_AT.load(Ordering::Acquire) != 0
        && image
            .read::<{ CALL.len() }>(image.at(SITE))
            .is_some_and(|call| call[0] == CALL[0] && call != CALL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_calls_the_worker() {
        for offset in [SITE, WORKER] {
            assert!(offset > 0x1000 && offset + 8 <= crate::image::MIN_IMAGE_SIZE);
        }
        assert_eq!(CALL[0], 0xE8);
        let rel = i32::from_le_bytes(CALL[1..].try_into().unwrap());
        assert_eq!(
            SITE.wrapping_add(5).wrapping_add_signed(i64::from(rel)),
            WORKER
        );
    }

    #[test]
    fn each_refused_hash_is_reported_once_and_every_refusal_counted() {
        let before = refused_count();
        refused();
        for hash in [0x72E7_3A29, 0x9866_AF61, 0x72E7_3A29] {
            note(hash);
        }
        assert_eq!(refused(), vec![0x72E7_3A29, 0x9866_AF61]);
        note(0x72E7_3A29);
        assert!(refused().is_empty());
        assert_eq!(refused_count() - before, 4);
    }
}
