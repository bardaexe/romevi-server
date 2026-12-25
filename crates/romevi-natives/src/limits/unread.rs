// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Indexes held to what any index of their kind must be, where the handler's own bound has not
//! been read in this build: a player index names a player only from 0 to the highest index a
//! player can have, and an index or a tracked point is never negative. A value outside names
//! nothing the game has, so refusing it takes nothing from a resource; the game's own bound,
//! which may be tighter, stays the game's.

use super::Limit;

/// The least index of an array.
const FIRST: f64 = 0.0;

/// The highest index a player can have: more is no player (as `romevi-game` reads the local
/// player's index, `script/story.rs`, `MAX_PLAYER_INDEX`).
const LAST_PLAYER: f64 = 255.0;

/// Player indexes the handler uses to find the player's own state.
const PLAYER: &str = "a player index is 0 to 255, and the game finds the player's state by \
                      the index given";

/// The number `_ADD_MEMBER_TO_AI_GROUP` takes after the ped.
const MEMBER: &str = "the game takes it as an index, and an index is never negative";

/// Tracked points, the numbers `CREATE_TRACKED_POINT` gives.
const TRACKED_POINT: &str = "the game uses the tracked point given to reach its table of them, \
                             and no tracked point is negative";

/// A limit of `least` to `most` on one parameter; `most` none for no upper bound of its own.
const fn between(
    native: &'static str,
    parameter: usize,
    least: f64,
    most: Option<f64>,
    why: &'static str,
) -> Limit {
    Limit {
        native,
        parameter,
        minimum: Some(least),
        maximum: most,
        why,
    }
}

/// Every limit of this file.
pub const UNREAD_LIMITS: &[Limit] = &[
    between(
        "RESET_PLAYER_INPUT_GAIT",
        0,
        FIRST,
        Some(LAST_PLAYER),
        PLAYER,
    ),
    between(
        "_RESET_PLAYER_HEALTH_RECHARGE",
        0,
        FIRST,
        Some(LAST_PLAYER),
        PLAYER,
    ),
    between("_ADD_MEMBER_TO_AI_GROUP", 1, FIRST, None, MEMBER),
    between(
        "_NUM_PIXELS_VISIBLE_AT_TRACKED_POINT",
        0,
        FIRST,
        None,
        TRACKED_POINT,
    ),
    between("SET_TRACKED_POINT_INFO", 0, FIRST, None, TRACKED_POINT),
    between("IS_TRACKED_POINT_VISIBLE", 0, FIRST, None, TRACKED_POINT),
    between("DESTROY_TRACKED_POINT", 0, FIRST, None, TRACKED_POINT),
];
