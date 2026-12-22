// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's `police` switch. Off (the default): no wanted level, set again every second
//! with the world's settings. On: this game's own police, which no other game shares; the game's
//! own most wanted level, read once before the framework first took it to 0, is given back once.

use std::sync::Mutex;

use serde_json::json;

use crate::game::{Game, native};

/// What this game did with the wanted level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Police {
    /// The game's own most wanted level, read before it was first forced; none before then, or
    /// when it could not be read.
    pub(super) game_max: Option<i64>,
    /// The maximum was read (or tried): it is never read again, since the framework's 0 would
    /// be read then.
    pub(super) read: bool,
    /// The wanted level is held at 0 now.
    pub(super) forced: bool,
}

static POLICE: Mutex<Police> = Mutex::new(Police {
    game_max: None,
    read: false,
    forced: false,
});

/// What to do this second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Read the game's maximum, then hold the wanted level at 0.
    ReadThenForce,
    /// Hold the wanted level at 0.
    Force,
    /// Give the game's maximum back (none: it is unknown, and stays 0).
    GiveBack(Option<i64>),
    /// The game's own police: nothing to do.
    Leave,
}

/// The step for `on` after `police`.
pub(super) fn step(on: bool, police: Police) -> Step {
    match (on, police.forced) {
        (false, _) if !police.read => Step::ReadThenForce,
        (false, _) => Step::Force,
        (true, true) => Step::GiveBack(police.game_max),
        (true, false) => Step::Leave,
    }
}

/// Whether the wanted level is held at 0 for a server.
pub(super) fn forced() -> bool {
    POLICE.lock().is_ok_and(|police| police.forced)
}

/// Every second with the world's settings: the wanted level as the `police` switch says.
pub(super) fn wanted(game: &Game, on: bool) {
    let Ok(mut police) = POLICE.lock() else {
        return;
    };
    match step(on, *police) {
        Step::ReadThenForce => {
            police.game_max = game.int(native!("GET_MAX_WANTED_LEVEL"), &[]);
            police.read = true;
            force(game);
            police.forced = true;
        }
        Step::Force => {
            force(game);
            police.forced = true;
        }
        Step::GiveBack(Some(level)) => {
            game.run(native!("SET_MAX_WANTED_LEVEL"), &[json!(level)]);
            tracing::info!(
                "systems: police on: this game's own police (most wanted level {level})"
            );
            police.forced = false;
        }
        Step::GiveBack(None) => {
            tracing::warn!(
                "systems: police on, but the game's own most wanted level was not read; it stays 0"
            );
            police.forced = false;
        }
        Step::Leave => {}
    }
}

/// No wanted level: the most is 0, and the player's own is cleared. This game's
/// `CLEAR_PLAYER_WANTED_LEVEL` takes the player's ped, not a player index.
fn force(game: &Game) {
    game.run(native!("SET_MAX_WANTED_LEVEL"), &[json!(0)]);
    if let Some(ped) = game.ped() {
        game.run(native!("CLEAR_PLAYER_WANTED_LEVEL"), &[ped]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn police_off_reads_the_game_s_maximum_once_then_holds_it_at_zero() {
        let fresh = Police::default();
        assert_eq!(step(false, fresh), Step::ReadThenForce);
        let forced = Police {
            game_max: Some(5),
            read: true,
            forced: true,
        };
        assert_eq!(step(false, forced), Step::Force);
        // On: given back once, then the game's own.
        assert_eq!(step(true, forced), Step::GiveBack(Some(5)));
        let given = Police {
            forced: false,
            ..forced
        };
        assert_eq!(step(true, given), Step::Leave);
        // Off again: held at 0 again, never read again.
        assert_eq!(step(false, given), Step::Force);
        // On from the start: never touched.
        assert_eq!(step(true, fresh), Step::Leave);
        // Not read: nothing to give back.
        let unread = Police {
            game_max: None,
            ..forced
        };
        assert_eq!(step(true, unread), Step::GiveBack(None));
    }
}
