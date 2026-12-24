// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own respawn after a death is held back in a server's world
//! ([`romevi_game::respawn`]): the server's spawn alone brings a player back, whether `death_system` is
//! on or a resource does it. Checked once a second, since the game may load its script library again. The
//! way to single player starts the game anew, so it is never given back: not in a switch to another
//! server either, where a dead player would be moved under its cover.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::respawn::Applied;

use crate::game::Game;

/// How often the library is looked at.
const CHECK_EVERY: Duration = Duration::from_secs(1);

/// What this game last did.
struct Done {
    checked: Option<Instant>,
    /// What the last check found, to log only changes.
    found: Option<Applied>,
}

static DONE: Mutex<Done> = Mutex::new(Done {
    checked: None,
    found: None,
});

/// One line for the log, when a check found something else than the one before.
pub(super) fn line(applied: Applied) -> String {
    match applied {
        Applied::Already | Applied::Changed => {
            "respawn: only the server brings a dead player back; the game's own is held".to_owned()
        }
        Applied::Missing(missing) => format!("respawn: the game's own is not held yet: {missing}"),
        Applied::Unexpected(at, bytes) => format!(
            "respawn: the game's own is NOT held, a dead player may be moved: the script library's \
             bytes at {at:#X} are not the expected ones ({})",
            bytes.iter().map(|b| format!("{b:02X}")).collect::<String>()
        ),
        Applied::ReadOnly => {
            "respawn: the game's own is NOT held, a dead player may be moved: the script library's \
             code cannot be written"
                .to_owned()
        }
    }
}

/// Whether what was found is wrong, and not only early.
fn wrong(applied: Applied) -> bool {
    matches!(applied, Applied::Unexpected(..) | Applied::ReadOnly)
}

/// Whether two findings read the same in the log.
fn same(before: Option<Applied>, now: Applied) -> bool {
    before.is_some_and(|before| line(before) == line(now))
}

/// Once a frame of a run into a server, before the player can die there.
///
/// # Safety
/// Inside the framework's script scope, on the game's main thread.
pub(super) unsafe fn tick(game: &Game, now: Instant) {
    let Ok(mut done) = DONE.lock() else {
        return;
    };
    let rests = |at: Instant| now.saturating_duration_since(at) < CHECK_EVERY;
    if done.checked.is_some_and(rests) {
        return;
    }
    done.checked = Some(now);
    // SAFETY: the caller's contract.
    let applied = unsafe { romevi_game::respawn::hold(game.image()) };
    if !same(done.found, applied) {
        match wrong(applied) {
            true => tracing::warn!("{}", line(applied)),
            false => tracing::info!("{}", line(applied)),
        }
    }
    done.found = Some(applied);
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_game::script::program::Missing;

    #[test]
    fn the_log_says_once_whether_it_is_held_and_warns_when_it_cannot_be() {
        assert!(!same(None, Applied::Changed));
        assert!(same(Some(Applied::Changed), Applied::Already));
        let early = Applied::Missing(Missing::NotLoaded);
        assert!(!wrong(early) && !same(Some(early), Applied::Changed));
        let foreign = Applied::Unexpected(0x7F_9430, [0xAB; romevi_game::respawn::WINDOW]);
        for applied in [foreign, Applied::ReadOnly] {
            assert!(wrong(applied) && line(applied).contains("NOT held"));
        }
        assert!(line(foreign).contains("0x7F9430") && line(foreign).contains("ABAB"));
    }
}
