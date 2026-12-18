// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sprint indoors: the local player runs and sprints inside buildings, homes and shops as they do
//! outdoors, on every server, with nothing to turn on.
//!
//! The game holds a ped to a walk indoors through two of its ped config flags: one that allows a
//! sprint in an interior, and one that keeps shops to a walk. Four times a second, while the
//! player is in the server's world, the first is kept on and the second off on the local
//! player's ped, with the game's own natives (no patch, no hook): the game's scripts clear them
//! now and then (a safe house, a respawn), and a new ped is checked at once. Other players'
//! stand-ins get both once, when they are made (`crate::game::ped_flags::free`). Nothing is
//! ever put back: there is no off.
//!
//! The flags' ids are checked against the game's own table of their names before anything is
//! set: a flag whose record is not as expected is left alone, and that is logged once.

// The two flag ids and the four-times-a-second check are from "Sprint Indoors & Hotel Fast Travel"
// 1.0.1 (https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel, commit 1d09979).
// MIT, Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors; the notice is in
// `NOTICE.md`.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::game::Game;
use crate::game::local::Reading;
use crate::game::ped_flags::{CAN_SPRINT_IN_INTERIOR, SHOP_SPEED_RESTRICTIONS, flags, get, set};

/// How often the flags are checked.
const EVERY: Duration = Duration::from_millis(250);

/// What to set, from what the ped has: `[can sprint in interior, shop speed restrictions]`,
/// `None` where the flag is as wanted already.
fn wanted(can_sprint: bool, shop_limit: bool) -> [Option<bool>; 2] {
    [(!can_sprint).then_some(true), shop_limit.then_some(false)]
}

/// Whether the flags are due for a check: the first time, every [`EVERY`], and at once for a
/// new ped.
fn due(last: Option<Instant>, now: Instant, ped_changed: bool) -> bool {
    ped_changed || last.is_none_or(|last| now.saturating_duration_since(last) >= EVERY)
}

/// The last check: when, and on which ped.
static LAST: Mutex<Option<(Instant, Value)>> = Mutex::new(None);

/// Once a frame: keep the local player's ped free to sprint indoors and run in shops.
pub(crate) fn tick(game: &Game, in_world: bool, reading: Option<&Reading>) {
    let Some(reading) = reading.filter(|_| in_world) else {
        return;
    };
    // The entity sets resources changed, in the interiors loaded here.
    crate::world::interiors::tick(game);
    let (sprint, shops) = flags(game.image());
    if !sprint && !shops {
        return;
    }
    let Ok(mut last) = LAST.lock() else { return };
    let now = Instant::now();
    let changed = last.as_ref().is_none_or(|(_, ped)| *ped != reading.ped);
    if !due(last.as_ref().map(|(at, _)| *at), now, changed) {
        return;
    }
    *last = Some((now, reading.ped.clone()));
    drop(last);
    let ped = &reading.ped;
    // A flag that could not be read is left as it is.
    let can_sprint = if sprint {
        get(game, ped, &CAN_SPRINT_IN_INTERIOR)
    } else {
        None
    };
    let shop_limit = if shops {
        get(game, ped, &SHOP_SPEED_RESTRICTIONS)
    } else {
        None
    };
    let [sprint_to, shops_to] = wanted(can_sprint.unwrap_or(true), shop_limit.unwrap_or(false));
    if let Some(on) = sprint_to {
        set(game, ped, &CAN_SPRINT_IN_INTERIOR, on);
    }
    if let Some(on) = shops_to {
        set(game, ped, &SHOP_SPEED_RESTRICTIONS, on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_flag_not_as_wanted_is_set() {
        assert_eq!(wanted(true, false), [None, None]);
        assert_eq!(wanted(false, false), [Some(true), None]);
        assert_eq!(wanted(true, true), [None, Some(false)]);
        assert_eq!(wanted(false, true), [Some(true), Some(false)]);
    }

    #[test]
    fn the_flags_are_checked_four_times_a_second_and_at_once_for_a_new_ped() {
        let start = Instant::now();
        assert!(due(None, start, false));
        assert!(!due(Some(start), start, false));
        assert!(!due(Some(start), start + Duration::from_millis(249), false));
        assert!(due(Some(start), start + EVERY, false));
        assert!(due(Some(start), start + Duration::from_millis(10), true));
        // A clock read before the last check (another thread's) is not a reason to check.
        assert!(!due(Some(start + EVERY), start, false));
    }
}
