// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The local player kept in the game's `PLAYER` relationship group. A body a script gives the
//! player (a new model, as the character creator's) can start in another group, such as the
//! street's; then nobody can be hit or shot, and the enter button takes a back seat instead of the
//! driver's. Once a second in free roam the player's group is read, and set back only when it is
//! wrong.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::game::{Game, native};

/// The game's relationship group of the local player (`PLAYER`).
pub(super) const PLAYER_GROUP: u32 = 0x6F07_83F5;
/// How often the local player's group is checked.
pub(super) const CHECK_EVERY: Duration = Duration::from_secs(1);

/// What to do with the local player's group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupStep {
    /// It is `PLAYER`, or could not be read: left alone.
    Leave,
    /// It is another group: set back to `PLAYER`.
    SetBack,
}

/// The step for a player whose group reads `group` (none: it could not be read).
pub(super) fn group_step(group: Option<u32>) -> GroupStep {
    match group {
        Some(group) if group != PLAYER_GROUP => GroupStep::SetBack,
        _ => GroupStep::Leave,
    }
}

/// Whether a check last made at `last` is due again at `now`.
pub(super) fn check_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|last| now.saturating_duration_since(last) >= CHECK_EVERY)
}

/// When the group was last checked, and how many times it was set back.
struct Checks {
    last: Option<Instant>,
    set_back: u32,
}

static CHECKS: Mutex<Checks> = Mutex::new(Checks {
    last: None,
    set_back: 0,
});

/// Once a frame: in free roam, the local player's group checked once a second and set back to
/// `PLAYER` when it is another. Setting it back is told in the log the first time, then each time
/// the count doubles.
pub(super) fn keep_player_group(game: &Game, free_roam: bool, now: Instant) {
    let Ok(mut checks) = CHECKS.lock() else {
        return;
    };
    if !free_roam || !check_due(checks.last, now) {
        return;
    }
    checks.last = Some(now);
    let Some(ped) = game.ped() else {
        return;
    };
    let group = game
        .int(
            native!("GET_PED_RELATIONSHIP_GROUP_HASH"),
            std::slice::from_ref(&ped),
        )
        .map(|group| group as u32);
    if group_step(group) == GroupStep::Leave {
        return;
    }
    game.run(
        native!("SET_PED_RELATIONSHIP_GROUP_HASH"),
        &[ped, json!(PLAYER_GROUP)],
    );
    checks.set_back = checks.set_back.saturating_add(1);
    if checks.set_back.is_power_of_two() {
        tracing::info!(
            "local player: relationship group {:08X} set back to PLAYER ({} times so far)",
            group.unwrap_or_default(),
            checks.set_back
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up group that is not `PLAYER`.
    const OTHER_GROUP: u32 = 0x0000_3001;

    #[test]
    fn only_a_group_other_than_player_is_set_back() {
        assert_eq!(group_step(Some(PLAYER_GROUP)), GroupStep::Leave);
        assert_eq!(group_step(Some(OTHER_GROUP)), GroupStep::SetBack);
        assert_eq!(group_step(Some(0)), GroupStep::SetBack);
        // Not read: nothing is written blindly.
        assert_eq!(group_step(None), GroupStep::Leave);
    }

    #[test]
    fn the_group_is_checked_once_a_second() {
        let start = Instant::now();
        assert!(check_due(None, start));
        assert!(!check_due(Some(start), start + CHECK_EVERY / 2));
        assert!(check_due(Some(start), start + CHECK_EVERY));
    }
}
