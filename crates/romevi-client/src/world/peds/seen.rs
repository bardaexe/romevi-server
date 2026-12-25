// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether a copy of a shared ped is drawn. The game makes every person hidden (`IS_ENTITY_VISIBLE`
//! false, alpha 0; read in the game on 2026-12-25), so each copy has to be shown once. One that rides
//! in a vehicle another game simulates is shown only once it sits there: the game does not always seat
//! it when it is asked first, and until then it would stand in the road. One that never gets there goes,
//! and is made anew later. One that sat there and is out of it is asked back a few times and then let
//! be; a seat its own game left is no seat any more (`super::falls`).

use std::time::{Duration, Instant};

use romevi_session::entity;
use serde_json::json;

use crate::game::{Game, entity as handle, motion, native};
use crate::world::registry;

/// How often one that is not in its seat yet is looked at, and asked into it again.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// The same for one that is seen already and rides.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// How many times in a row one that sat in its seat already is asked back into it.
const ASKED_BACK: u8 = 3;

/// How long one is kept hidden: a copy that is not in its seat by then goes.
const HIDDEN_FOR: Duration = Duration::from_secs(10);

/// How a copy is drawn now, and when it was last looked at.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Seen {
    shown: Option<bool>,
    looked: Option<Instant>,
    /// How many times in a row it was asked back into the seat it sat in.
    asked: u8,
    /// Since when it is kept hidden.
    hidden: Option<Instant>,
}

impl Seen {
    /// Whether it is time to look at one that `rides` in a vehicle, or not.
    fn due(&self, rides: bool, now: Instant) -> bool {
        let every = match self.shown {
            Some(true) if !rides => return false,
            Some(true) => LOOK_AGAIN,
            _ => LOOK_EVERY,
        };
        self.looked
            .is_none_or(|at| now.saturating_duration_since(at) >= every)
    }

    /// It `may` be seen, or not yet: what is told the game, if anything. Once seen it stays so.
    fn turn(&mut self, may: bool, now: Instant) -> Option<bool> {
        self.looked = Some(now);
        if self.shown == Some(true) {
            return None;
        }
        self.hidden = (!may).then(|| self.hidden.unwrap_or(now));
        (self.shown.replace(may) != Some(may)).then_some(may)
    }

    /// Whether one that is not in its seat is asked into it: always until it was seen there, then
    /// [`ASKED_BACK`] times in a row.
    fn asks(&mut self) -> bool {
        if self.shown != Some(true) {
            return true;
        }
        let asks = self.asked < ASKED_BACK;
        self.asked = self.asked.saturating_add(1);
        asks
    }

    /// Whether it was kept hidden for too long at `now`.
    fn hopeless(&self, now: Instant) -> bool {
        self.hidden
            .is_some_and(|since| now.saturating_duration_since(since) >= HIDDEN_FOR)
    }
}

/// Show the copy `guid` of `shared`, or keep it hidden until it is in the seat the views give it.
/// `rides`: its seat is this frame's to take (not dead, and not walking into it by its own task).
/// Whether the copy is of no use: the game never seated it.
pub(super) fn step(
    game: &Game,
    seen: &mut Seen,
    (shared, guid): (&entity::Shared, u128),
    entities: &[entity::Shared],
    rides: bool,
) -> bool {
    let now = Instant::now();
    let seat = entity::Shared::seat_of_ped(entities, shared.id).filter(|_| rides);
    if !seen.due(seat.is_some(), now) {
        return false;
    }
    let may = seat.is_none_or(|(vehicle, place)| {
        registry::vehicle(vehicle).is_some_and(|car| sits(game, seen, guid, car, place))
    });
    if let Some(shown) = seen.turn(may, now) {
        let ped = handle(guid);
        game.run(native!("SET_ENTITY_VISIBLE"), &[ped.clone(), json!(shown)]);
        if shown {
            game.run(native!("RESET_ENTITY_ALPHA"), &[ped]);
        }
    }
    seen.hopeless(now)
}

/// Whether the ped `guid` is in `car`; asked into its seat `place` when it is not, and not limp.
fn sits(game: &Game, seen: &mut Seen, guid: u128, car: u128, place: i8) -> bool {
    let (ped, car) = (handle(guid), handle(car));
    if game.bool(
        native!("IS_PED_IN_VEHICLE"),
        &[
            ped.clone(),
            car.clone(),
            json!(false),
            json!(false),
            json!(false),
        ],
    ) {
        seen.asked = 0;
        return true;
    }
    if !motion::limp(game, &ped) && seen.asks() {
        game.run(native!("SET_PED_INTO_VEHICLE"), &[ped, car, json!(place)]);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_on_foot_is_shown_once_and_then_left_alone() {
        let start = Instant::now();
        let mut seen = Seen::default();
        assert!(seen.due(false, start), "the game made it hidden");
        assert_eq!(seen.turn(true, start), Some(true));
        assert!(
            !seen.due(false, start + LOOK_AGAIN),
            "a resource may hide it"
        );
    }

    #[test]
    fn one_that_is_not_in_its_seat_yet_stays_hidden_and_is_looked_at_again() {
        let start = Instant::now();
        let mut seen = Seen::default();
        assert_eq!(seen.turn(false, start), Some(false));
        assert!(!seen.due(true, start));
        assert!(seen.due(true, start + LOOK_EVERY));
        assert_eq!(seen.turn(false, start + LOOK_EVERY), None);
        assert_eq!(seen.turn(true, start + LOOK_EVERY * 2), Some(true));
    }

    #[test]
    fn one_the_game_never_seats_goes_in_the_end() {
        let start = Instant::now();
        let mut seen = Seen::default();
        seen.turn(false, start);
        seen.turn(false, start + HIDDEN_FOR / 2);
        assert!(!seen.hopeless(start + HIDDEN_FOR / 2));
        assert!(seen.hopeless(start + HIDDEN_FOR));
        seen.turn(true, start + HIDDEN_FOR);
        assert!(!seen.hopeless(start + HIDDEN_FOR * 3), "it got there");
    }

    #[test]
    fn one_that_sat_is_asked_back_a_few_times_only() {
        let mut seen = Seen::default();
        assert!((0..100).all(|_| seen.asks()), "until it sits, always");
        seen.turn(true, Instant::now());
        let asked = (0..100).filter(|_| seen.asks()).count();
        assert_eq!(asked, usize::from(ASKED_BACK));
    }

    #[test]
    fn one_seen_already_that_rides_is_looked_after_but_never_hidden() {
        let start = Instant::now();
        let mut seen = Seen::default();
        assert_eq!(seen.turn(true, start), Some(true));
        assert!(!seen.due(true, start + LOOK_EVERY));
        assert!(seen.due(true, start + LOOK_AGAIN));
        assert_eq!(seen.turn(false, start + LOOK_AGAIN), None);
    }
}
