// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's natives behind [`Scene`]: what this game has for an id, and attaching and letting
//! go. A bone is the target's bone tag for a ped (`GET_PED_BONE_INDEX`) and its name's hash for a
//! vehicle or an object (`GET_ENTITY_BONE_INDEX_BY_NAME`); 0, or one the target lacks, is its
//! origin (bone index [`ORIGIN`]).

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;
use romevi_session::order::Fastening;
use serde_json::{Value, json};

use super::keep::Scene;
use crate::game::local::Reading;
use crate::game::{Game, entity, native};
use crate::world::registry;

/// The bone index of an entity's origin: its root.
const ORIGIN: i64 = 0;
/// What the bone lookups give for a bone the entity lacks.
const NO_BONE: i64 = -1;
/// `ATTACH_ENTITY_TO_ENTITY`'s last argument (`vertexIndex`). What this game reads in it, and in
/// `p9` and `useSoftPinning` (both passed false), still needs checking in the game: 2 is what
/// scripts commonly pass to fasten a person, not a value traced here.
const VERTEX_INDEX: i64 = 2;

pub(super) struct GameScene<'g, 'a> {
    game: &'g Game<'a>,
    me: Option<PlayerId>,
    ped: Option<u128>,
}

impl<'g, 'a> GameScene<'g, 'a> {
    pub(super) fn new(game: &'g Game<'a>, me: Option<PlayerId>, reading: Option<&Reading>) -> Self {
        Self {
            game,
            me,
            ped: reading.and_then(|reading| guid(&reading.ped)),
        }
    }

    /// The bone index of `bone` on `target` (the server's `target_id`).
    fn bone_index(&self, target: u128, target_id: u64, bone: u32) -> i64 {
        if bone == 0 {
            return ORIGIN;
        }
        let ped = EntityId::new(target_id).is_none_or(|id| registry::ped(id).is_some());
        let found = if ped {
            self.game.int(
                native!("GET_PED_BONE_INDEX"),
                &[entity(target), json!(bone)],
            )
        } else {
            self.game.int(
                native!("GET_ENTITY_BONE_INDEX_BY_NAME"),
                &[entity(target), json!(bone)],
            )
        };
        found.filter(|index| *index != NO_BONE).unwrap_or(ORIGIN)
    }
}

/// An entity a native gave, as its two cells' number.
fn guid(value: &Value) -> Option<u128> {
    u128::from_str_radix(value.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

/// The rotation `ATTACH_ENTITY_TO_ENTITY` is given for a fastening's `rotation`: the wire and the
/// script API carry degrees, and the native takes radians (its worker takes the sines and cosines
/// of half the rotation as it is given, with no conversion; `docs/design/NATIVES-TRACED.md`,
/// batch 56).
fn turn_for_the_game(rotation: [f32; 3]) -> [f32; 3] {
    rotation.map(f32::to_radians)
}

/// A vector as the natives take it.
fn vector(value: [f32; 3]) -> Value {
    json!({"x": value[0], "y": value[1], "z": value[2]})
}

impl Scene for GameScene<'_, '_> {
    fn entity(&self, id: u64) -> Option<u128> {
        let found = match EntityId::new(id) {
            Some(shared) => registry::shared_local(shared),
            None if self.me == Some(PlayerId::new(id)) => self.ped,
            None => registry::stand_in(PlayerId::new(id)),
        };
        found.filter(|guid| self.game.valid(*guid))
    }

    fn attached(&self, subject: u128, target: u128) -> bool {
        self.game.bool(
            native!("IS_ENTITY_ATTACHED_TO_ENTITY"),
            &[entity(subject), entity(target)],
        )
    }

    fn attach(&mut self, subject: u128, (target, target_id): (u128, u64), how: &Fastening) {
        let bone = self.bone_index(target, target_id, how.bone);
        // p9 and useSoftPinning off, isPed on for a person: see [`VERTEX_INDEX`].
        let person = EntityId::new(how.subject).is_none();
        self.game.run(
            native!("ATTACH_ENTITY_TO_ENTITY"),
            &[
                entity(subject),
                entity(target),
                json!(bone),
                vector(how.offset),
                vector(turn_for_the_game(how.rotation)),
                json!(false),
                json!(false),
                json!(how.collision),
                json!(person),
                json!(VERTEX_INDEX),
            ],
        );
    }

    fn detach(&mut self, subject: u128) {
        if self.game.valid(subject) {
            self.game.run(
                native!("DETACH_ENTITY"),
                &[entity(subject), json!(true), json!(true)],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use super::turn_for_the_game;

    #[test]
    fn a_fastening_s_degrees_reach_the_game_as_radians() {
        assert_eq!(turn_for_the_game([0.0, 0.0, 90.0]), [0.0, 0.0, FRAC_PI_2]);
        assert_eq!(turn_for_the_game([-180.0, 180.0, 0.0]), [-PI, PI, 0.0]);
        assert_eq!(turn_for_the_game([0.0; 3]), [0.0; 3]);
    }
}
