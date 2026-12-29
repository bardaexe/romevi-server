// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether somebody else can take a person's place now ([`super::successor`]): not while the game has
//! their body in its hands (limp, falling, climbing, on the way into a seat or out of one, hung on
//! something), and better not in the middle of what a new person would have to begin again.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::game::{Game, NamedNative, motion, native};

/// How long a person who is only [`Moment::Busy`] is waited for: longer in the old clothes is worse than
/// one movement begun again.
pub(super) const PATIENCE: Duration = Duration::from_secs(10);

/// What a person is doing, for somebody who is to take their place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Moment {
    /// Nothing that would be seen to break off.
    Free,
    /// Something a new person begins again: a shot, a reload, aiming, a blow, a seat on a bench.
    Busy,
    /// The game holds the body: nobody takes this place now.
    Held,
}

/// The person `ped`. `fastened`: a resource fastened them to something, and whoever comes is fastened again.
pub(super) fn moment(game: &Game, ped: &Value, fastened: bool) -> Moment {
    if holds_body(game, ped, fastened) {
        Moment::Held
    } else if busy(game, ped) {
        Moment::Busy
    } else {
        Moment::Free
    }
}

fn any(game: &Game, ped: &Value, natives: &[&'static NamedNative]) -> bool {
    natives
        .iter()
        .any(|native| game.bool(*native, std::slice::from_ref(ped)))
}

fn holds_body(game: &Game, ped: &Value, fastened: bool) -> bool {
    let dying = game.bool(native!("IS_PED_DEAD_OR_DYING"), &[ped.clone(), json!(true)]);
    if dying || motion::limp(game, ped) {
        return true;
    }
    // On the way in, on the way out and at the door, then only sitting there.
    let rides = |ways: bool| {
        game.bool(
            native!("IS_PED_IN_ANY_VEHICLE"),
            &[ped.clone(), json!(ways), json!(ways), json!(ways)],
        )
    };
    let sits = rides(false);
    if sits != rides(true) {
        return true;
    }
    let moves = [
        native!("IS_PED_FALLING"),
        native!("IS_PED_FALLING_OVER"),
        native!("IS_PED_JUMPING"),
        native!("IS_PED_CLIMBING"),
        native!("_IS_PED_CLIMBING_LADDER"),
        native!("IS_PED_VAULTING"),
        native!("IS_PED_GETTING_UP"),
        native!("IS_PED_GETTING_INTO_A_VEHICLE"),
        native!("IS_PED_JUMPING_OUT_OF_VEHICLE"),
    ];
    // The game hangs whoever sits in a vehicle on it too.
    any(game, ped, &moves)
        || (!sits && !fastened && any(game, ped, &[native!("IS_ENTITY_ATTACHED")]))
}

fn busy(game: &Game, ped: &Value) -> bool {
    let acts = [
        native!("IS_PED_SHOOTING"),
        native!("IS_PED_RELOADING"),
        native!("IS_PED_IN_MELEE_COMBAT"),
        native!("_IS_PED_AIMING"),
    ];
    any(game, ped, &acts)
        || game.bool(
            native!("IS_PED_USING_ANY_SCENARIO"),
            &[ped.clone(), json!(true)],
        )
        || (any(game, ped, &[native!("IS_ENTITY_IN_AIR")])
            && !any(game, ped, &[native!("_IS_ENTITY_FROZEN")]))
}

/// What somebody ready to take a place does at a [`Moment`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    Now,
    Wait,
    /// They waited in vain for too long: they go, and another is made once the place can be taken.
    Leave,
}

/// The waiting of somebody who is ready.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Waiting(Option<Instant>);

impl Waiting {
    pub(super) fn turn(&mut self, moment: Moment, now: Instant) -> Turn {
        let since = *self.0.get_or_insert(now);
        let long = now.saturating_duration_since(since) >= PATIENCE;
        match (moment, long) {
            (Moment::Free, _) | (Moment::Busy, true) => Turn::Now,
            (Moment::Held, true) => Turn::Leave,
            _ => Turn::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_is_ready_takes_a_free_place_at_once_and_a_busy_one_after_a_while() {
        let start = Instant::now();
        assert_eq!(Waiting::default().turn(Moment::Free, start), Turn::Now);
        let mut waiting = Waiting::default();
        assert_eq!(waiting.turn(Moment::Busy, start), Turn::Wait);
        assert_eq!(waiting.turn(Moment::Busy, start + PATIENCE / 2), Turn::Wait);
        assert_eq!(waiting.turn(Moment::Free, start + PATIENCE / 2), Turn::Now);
        assert_eq!(waiting.turn(Moment::Busy, start + PATIENCE), Turn::Now);
    }

    #[test]
    fn a_body_the_game_holds_is_never_replaced_and_nobody_stands_by_for_ever() {
        let start = Instant::now();
        let mut waiting = Waiting::default();
        assert_eq!(waiting.turn(Moment::Held, start), Turn::Wait);
        assert_eq!(waiting.turn(Moment::Held, start + PATIENCE / 2), Turn::Wait);
        assert_eq!(waiting.turn(Moment::Held, start + PATIENCE), Turn::Leave);
    }
}
