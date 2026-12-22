// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The three starters of the game's story save are refused; the player's settings are not touched.
//!
//! The game writes everything it keeps through one queue of storage jobs (`+0x58E20F0` puts a
//! job in, the only writer of the ring at `+0x78CCCA0`; 23 calls). Three kinds of job write the
//! story's data to the player's storage, and each has one starter (every direct caller in the
//! executable was listed, and no pointer to one is in its data):
//!
//! - the auto save (kind 0x10, job `+0x289FA50`), started by `+0x28BB740`, which only
//!   `_REQUEST_AUTO_SAVE` reaches: its handler calls the worker `+0x4481C60` at
//!   [`AUTO_SAVE_CALL`];
//! - the script save (kind 0xC, job `+0x28B80B0`), started by `+0x28BB500`, which only
//!   `_REQUEST_SCRIPT_SAVE` reaches: its handler calls the worker `+0x44817F0` at
//!   [`SCRIPT_SAVE_CALL`];
//! - the save a player makes in the pause menu (kind 0xB, job `+0x2899EB0`), started by
//!   [`MENU_WORKER`] with 0 (any other number loads), which only the menu's page calls, at
//!   [`MENU_CALL`]. No native is involved.
//!
//! The two natives' calls are replaced by one that always answers 0, the workers' own answer
//! while a load is pending. The menu's call is replaced by one that answers 0 for a save, the
//! worker's own answer while such a job waits, and passes a load on. When a save was refused
//! there is kept ([`refused_in_menu`]), so the framework can say why nothing happened.
//!
//! `_QUEUE_SAVEGAME_OPERATION` (`+0x28BB810`, job kind 0x16) is left alone: it copies the story's
//! data to one of two snapshots in memory (job `+0x289F070`, whose steps never reach the
//! storage), which the game's missions go back to. `_PLM_QUEUE_SAVEGAME_OPERATION_WITH_PARAM`
//! (`+0x28BB900`, kind 0x19) puts such a snapshot back, and `_PLM_QUEUE_SAVEGAME_DELETE`
//! (`+0x1CBB980`, kind 0x18) drops one. The player's settings and profile are jobs of their own
//! (`+0x27D7F00`, `+0x27D7F30`), saved as before.
//!
//! Each call's five bytes are checked before it is replaced. The development probe's counting
//! hooks on the handlers' first bytes stay as they are.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use crate::image::Image;

/// The auto save's call to its worker, the worker, and the call's bytes.
pub const AUTO_SAVE_CALL: u64 = 0x446_0FCE;
pub const AUTO_SAVE_WORKER: u64 = 0x448_1C60;
pub const AUTO_SAVE_BYTES: [u8; 5] = [0xE8, 0x8D, 0x0C, 0x02, 0x00];
/// The script save's call to its worker, the worker, and the call's bytes.
pub const SCRIPT_SAVE_CALL: u64 = 0x446_119E;
pub const SCRIPT_SAVE_WORKER: u64 = 0x448_17F0;
pub const SCRIPT_SAVE_BYTES: [u8; 5] = [0xE8, 0x4D, 0x06, 0x02, 0x00];

/// The pause menu's call for its save and load rows (`+0x23519E0`, a page's own function), what
/// it calls, and the call's bytes.
pub const MENU_CALL: u64 = 0x235_1A26;
pub const MENU_WORKER: u64 = 0x28B_BCF0;
pub const MENU_BYTES: [u8; 5] = [0xE8, 0xC5, 0xA2, 0x56, 0x00];
/// What the menu gives its worker for a save.
const MENU_SAVES: u32 = 0;

/// The answer of a save request that does nothing.
const NOT_NOW: u64 = 0;

/// The menu's worker in the mapped game, for its loads; 0 before [`install`].
static MENU_WORKER_AT: AtomicU64 = AtomicU64::new(0);

/// Every starter of a story save is refused.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// Whether every starter of a story save is refused ([`install`]), the pause menu's among them.
/// What this game changes in its state is then in no story save.
pub fn refused() -> bool {
    REFUSED.load(Ordering::Acquire)
}

/// Whether nothing of `replaced` was left as the game has it.
fn all_in(replaced: &[(&str, Replaced)]) -> bool {
    !replaced.is_empty() && replaced.iter().all(|(_, one)| *one == Replaced::In)
}

/// When the player last chose to save in the pause menu.
static MENU_REFUSED: Mutex<Option<Instant>> = Mutex::new(None);

/// When the player last chose to save in the pause menu and was refused, if ever.
pub fn refused_in_menu() -> Option<Instant> {
    *MENU_REFUSED.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the two natives reach instead of their worker.
extern "C" fn no_save() -> u64 {
    NOT_NOW
}

/// What the pause menu reaches instead of its worker: a save does nothing, a load goes on.
extern "C" fn menu(operation: u32) -> u64 {
    let worker = MENU_WORKER_AT.load(Ordering::Acquire);
    if operation == MENU_SAVES {
        *MENU_REFUSED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        return NOT_NOW;
    }
    if worker == 0 {
        return NOT_NOW;
    }
    // SAFETY: the game's function this call went to (its call's bytes and target were checked
    // when it was replaced), with the one argument the menu gave, on the menu's own thread.
    let worker: extern "C" fn(u32) -> u64 = unsafe { std::mem::transmute(worker as usize) };
    worker(operation)
}

/// What came of one replacement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replaced {
    In,
    /// The call's bytes are not this build's.
    NotThisBuild,
    /// The runtime refused, with its code.
    Refused(i32),
}

/// One call replaced: its name for the log, the call, what it calls, its bytes, and what it
/// reaches instead.
type Site = (&'static str, u64, u64, [u8; 5], u64);

/// The three calls that start a story save.
fn sites() -> [Site; 3] {
    let no_save = no_save as *const () as u64;
    [
        (
            "_REQUEST_AUTO_SAVE",
            AUTO_SAVE_CALL,
            AUTO_SAVE_WORKER,
            AUTO_SAVE_BYTES,
            no_save,
        ),
        (
            "_REQUEST_SCRIPT_SAVE",
            SCRIPT_SAVE_CALL,
            SCRIPT_SAVE_WORKER,
            SCRIPT_SAVE_BYTES,
            no_save,
        ),
        (
            "the pause menu's save",
            MENU_CALL,
            MENU_WORKER,
            MENU_BYTES,
            menu as *const () as u64,
        ),
    ]
}

/// Replace the three calls. Only while the runtime is attaching the framework; once. What came
/// of each, by its name.
pub fn install(image: &Image) -> [(&'static str, Replaced); 3] {
    let host = image.host();
    MENU_WORKER_AT.store(image.at(MENU_WORKER), Ordering::Release);
    let replaced = sites().map(|(name, call, worker, bytes, instead)| {
        if image.read::<5>(image.at(call)) != Some(bytes) {
            return (name, Replaced::NotThisBuild);
        }
        // SAFETY: the runtime checks the call at the site goes to the worker; each replacement
        // takes what the worker took and gives an answer the worker gives itself.
        let code = unsafe { (host.replace)(image.at(call), image.at(worker), instead) };
        (
            name,
            if code == 0 {
                Replaced::In
            } else {
                Replaced::Refused(code)
            },
        )
    });
    REFUSED.store(all_in(&replaced), Ordering::Release);
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saves_are_refused_only_when_every_starter_is() {
        let names = sites().map(|(name, ..)| name);
        assert!(all_in(&names.map(|name| (name, Replaced::In))));
        for left in names {
            for outcome in [Replaced::NotThisBuild, Replaced::Refused(-3)] {
                let replaced =
                    names.map(|name| (name, if name == left { outcome } else { Replaced::In }));
                assert!(!all_in(&replaced), "{left}");
            }
        }
        assert!(!all_in(&[]));
        assert!(
            !refused(),
            "nothing is refused before the calls are replaced"
        );
    }

    #[test]
    fn each_call_reaches_its_worker() {
        for (_, call, worker, bytes, _) in sites() {
            assert_eq!(bytes[0], 0xE8);
            let displacement = i32::from_le_bytes(bytes[1..].try_into().unwrap());
            assert_eq!(
                call.wrapping_add(5)
                    .wrapping_add_signed(i64::from(displacement)),
                worker
            );
            assert!(call > 0x1000 && worker + 8 <= crate::image::MIN_IMAGE_SIZE);
        }
    }

    #[test]
    fn a_save_request_is_answered_not_now() {
        assert_eq!(no_save(), 0);
    }

    /// Stands in for the game's worker: what it was given, marked.
    extern "C" fn worker(operation: u32) -> u64 {
        0x100 | u64::from(operation)
    }

    #[test]
    fn the_pause_menu_saves_nothing_and_still_loads() {
        assert_eq!(menu(1), 0, "nothing to call before the calls are replaced");
        MENU_WORKER_AT.store(worker as *const () as u64, Ordering::Release);
        assert_eq!(menu(1), 0x101);
        assert_eq!(refused_in_menu(), None, "a load is not refused");
        assert_eq!(menu(MENU_SAVES), 0);
        assert!(refused_in_menu().is_some(), "a refused save is noted");
        MENU_WORKER_AT.store(0, Ordering::Release);
    }
}
