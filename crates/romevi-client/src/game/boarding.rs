// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the local player is on the game's own way into a vehicle's seat or out of it, for the
//! others' games ([`action::BOARDING`]): on foot while the game says they are getting in; in a
//! vehicle once they sat in it and the game no longer has them sitting. The end of a way in is
//! not a way out, a reading that fails sends nothing, and a dead player is on no way.

use std::sync::atomic::{AtomicBool, Ordering};

use romevi_session::action;
use serde_json::Value;

use crate::game::{Game, NamedNative, native};

/// The local player sat in the vehicle they are in: a way out may start. Cleared on foot and with
/// the session.
static SAT: AtomicBool = AtomicBool::new(false);

/// What the game says of the local player for [`on_a_way`]: each read only where the rule needs
/// it (none: not read, or the read failed).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Signs {
    /// `IS_PED_GETTING_INTO_A_VEHICLE`, read on foot.
    pub getting_in: Option<bool>,
    /// `IS_PED_SITTING_IN_ANY_VEHICLE`, read in a vehicle.
    pub sitting: Option<bool>,
}

/// Whether a player whose other flags are `flags` is on a way into or out of a seat (`sat`: they
/// sat in the vehicle they are in, kept between frames).
pub(crate) fn on_a_way(sat: &mut bool, flags: u16, signs: Signs) -> bool {
    if flags & action::DEAD != 0 {
        *sat = false;
        return false;
    }
    if flags & action::IN_VEHICLE == 0 {
        *sat = false;
        return signs.getting_in == Some(true);
    }
    match signs.sitting {
        Some(true) => {
            *sat = true;
            false
        }
        Some(false) => *sat,
        None => false,
    }
}

/// `flags` with [`action::BOARDING`] when the local player `ped` is on a way: the game read for
/// what the rule needs.
pub(crate) fn with_boarding(game: &Game, ped: &Value, flags: u16) -> u16 {
    let one = std::slice::from_ref(ped);
    let read = |name: &'static NamedNative| {
        game.call(name, one)
            .and_then(|results| results.first()?.as_bool())
    };
    let signs = if flags & action::DEAD != 0 {
        Signs::default()
    } else if flags & action::IN_VEHICLE == 0 {
        Signs {
            getting_in: read(native!("IS_PED_GETTING_INTO_A_VEHICLE")),
            sitting: None,
        }
    } else {
        Signs {
            getting_in: None,
            sitting: read(native!("IS_PED_SITTING_IN_ANY_VEHICLE")),
        }
    };
    let mut sat = SAT.load(Ordering::Relaxed);
    let boarding = on_a_way(&mut sat, flags, signs);
    SAT.store(sat, Ordering::Relaxed);
    if boarding {
        flags | action::BOARDING
    } else {
        flags
    }
}

/// The session ended: the next vehicle starts with no seat sat in.
pub(crate) fn clear() {
    SAT.store(false, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signs(getting_in: Option<bool>, sitting: Option<bool>) -> Signs {
        Signs {
            getting_in,
            sitting,
        }
    }

    #[test]
    fn on_foot_the_way_in_lasts_while_the_game_says_getting_in() {
        let mut sat = false;
        assert!(on_a_way(&mut sat, 0, signs(Some(true), None)));
        assert!(!on_a_way(&mut sat, 0, signs(Some(false), None)));
        // A failed read sends nothing.
        assert!(!on_a_way(&mut sat, 0, signs(None, None)));
        assert!(!sat);
    }

    #[test]
    fn the_way_out_starts_only_after_sitting() {
        let mut sat = false;
        // In the vehicle, not sitting yet: the end of the way in, not a way out.
        assert!(!on_a_way(
            &mut sat,
            action::IN_VEHICLE,
            signs(None, Some(false))
        ));
        assert!(!on_a_way(
            &mut sat,
            action::IN_VEHICLE,
            signs(None, Some(true))
        ));
        assert!(sat);
        // Sat, and no longer sitting: on the way out.
        assert!(on_a_way(
            &mut sat,
            action::IN_VEHICLE,
            signs(None, Some(false))
        ));
        // A failed read sends nothing, and keeps what was sat.
        assert!(!on_a_way(&mut sat, action::IN_VEHICLE, signs(None, None)));
        assert!(sat);
        // Out on foot: the next vehicle starts again.
        assert!(!on_a_way(&mut sat, 0, signs(Some(false), None)));
        assert!(!sat);
        assert!(!on_a_way(
            &mut sat,
            action::IN_VEHICLE,
            signs(None, Some(false))
        ));
    }

    #[test]
    fn a_dead_player_is_on_no_way() {
        let mut sat = true;
        let dead = action::DEAD | action::IN_VEHICLE;
        assert!(!on_a_way(&mut sat, dead, signs(Some(true), Some(false))));
        assert!(!sat);
        assert!(!on_a_way(&mut sat, action::DEAD, signs(Some(true), None)));
    }
}
