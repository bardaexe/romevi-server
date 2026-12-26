// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The streets' cyclists. The order to drive about makes nobody ride a bicycle, and one who rides and
//! gets it stops for good (seen in the game, 26 December 2026; nor does any other order of the game make
//! anyone ride). So a game leaves its own cyclists to what they do, and one it takes over from another
//! game, who would sit still on the bicycle, gets off and walks on.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;
use serde_json::json;

use crate::game::{Game, entity as handle, motion, native};
use crate::world::registry;

/// One who has not got off by then is let be.
const GETS_OFF_WITHIN: Duration = Duration::from_secs(10);

/// `TASK_WANDER_STANDARD`'s heading and flags, as the streets' people on foot get them.
const WANDER_HEADING: f32 = 10.0;
const WANDER_FLAGS: i32 = 10;

/// What a game knows of the cyclists.
#[derive(Default)]
pub(super) struct Cyclists {
    /// Vehicles of this game's own population that no other game has simulated, by shared entity: whoever
    /// rides one still does what the game gave them to do.
    own: BTreeSet<EntityId>,
    /// Riders told to get off, and when: they walk on once they stand.
    off: BTreeMap<EntityId, Instant>,
}

impl Cyclists {
    /// The server took `vehicle` of this game's own population.
    pub(super) fn of_this_game(&mut self, vehicle: EntityId) {
        self.own.insert(vehicle);
    }

    /// `vehicle` is simulated by another game now: what its driver did here is over.
    pub(super) fn of_another(&mut self, vehicle: EntityId) {
        self.own.remove(&vehicle);
    }

    /// Whether the rider of `bicycle`, which this game simulates, gets off: they are not of this game.
    fn gets_off(&self, bicycle: EntityId) -> bool {
        !self.own.contains(&bicycle)
    }

    /// Only what is still `listed` is kept.
    pub(super) fn keep(&mut self, listed: impl Fn(&EntityId) -> bool) {
        self.own.retain(&listed);
        self.off.retain(|rider, _| listed(rider));
    }

    /// Those due to walk on at `now`: whoever `stands`. One who did not get off in time is forgotten.
    fn walk(&mut self, now: Instant, stands: impl Fn(EntityId) -> bool) -> Vec<EntityId> {
        self.off
            .retain(|_, since| now.saturating_duration_since(*since) < GETS_OFF_WITHIN);
        let due: Vec<EntityId> = self.off.keys().copied().filter(|id| stands(*id)).collect();
        self.off.retain(|rider, _| !due.contains(rider));
        due
    }
}

/// The cyclist `rider` (this game's `ped`) on `bicycle` (this game's `guid`), whom this game simulates now.
pub(super) fn ride_or_walk(
    game: &Game,
    cyclists: &mut Cyclists,
    (rider, ped): (EntityId, u128),
    (bicycle, guid): (EntityId, u128),
) {
    if cyclists.gets_off(bicycle) {
        get_off(game, cyclists, rider, (ped, guid));
    }
}

/// Whether a copy of `model` is a bicycle.
pub(super) fn is_bicycle(game: &Game, model: u64) -> bool {
    game.bool(
        native!("IS_THIS_MODEL_A_BICYCLE"),
        &[json!(model.cast_signed())],
    )
}

/// `rider` (this game's `ped`) gets off their bicycle (this game's `bicycle`).
fn get_off(game: &Game, cyclists: &mut Cyclists, rider: EntityId, (ped, bicycle): (u128, u128)) {
    let none = || json!(0);
    let arguments = [handle(ped), handle(bicycle), none(), none(), none(), none()];
    game.run(native!("TASK_LEAVE_VEHICLE"), &arguments);
    cyclists.off.insert(rider, Instant::now());
}

/// Whoever got off walks on.
pub(super) fn walk_on(game: &Game, cyclists: &mut Cyclists) {
    if cyclists.off.is_empty() {
        return;
    }
    let stands = |rider: EntityId| {
        registry::ped(rider).map(handle).is_some_and(|ped| {
            let rides = [ped.clone(), json!(false), json!(false), json!(false)];
            !game.bool(native!("IS_PED_IN_ANY_VEHICLE"), &rides) && !motion::limp(game, &ped)
        })
    };
    for rider in cyclists.walk(Instant::now(), stands) {
        if let Some(ped) = registry::ped(rider) {
            let arguments = [handle(ped), json!(WANDER_HEADING), json!(WANDER_FLAGS)];
            game.run(native!("TASK_WANDER_STANDARD"), &arguments);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u64) -> EntityId {
        EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE) + n).unwrap()
    }

    #[test]
    fn only_a_cyclist_of_another_game_gets_off() {
        let mut cyclists = Cyclists::default();
        assert!(cyclists.gets_off(id(1)), "given to this game at once");
        cyclists.of_this_game(id(2));
        assert!(!cyclists.gets_off(id(2)), "this game's own rides on");
        cyclists.of_another(id(2));
        assert!(cyclists.gets_off(id(2)), "back from another game");
        cyclists.of_this_game(id(3));
        cyclists.keep(|_| false);
        assert!(cyclists.own.is_empty(), "gone meanwhile");
    }

    #[test]
    fn one_who_got_off_walks_on_once_and_one_who_does_not_is_let_be() {
        let start = Instant::now();
        let mut cyclists = Cyclists::default();
        cyclists.off.insert(id(1), start);
        cyclists.off.insert(id(2), start);
        assert!(cyclists.walk(start, |_| false).is_empty());
        assert_eq!(cyclists.walk(start, |rider| rider == id(1)), [id(1)]);
        assert!(cyclists.walk(start, |rider| rider == id(1)).is_empty());
        assert!(cyclists.walk(start + GETS_OFF_WITHIN, |_| true).is_empty());
    }
}
