// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The bake's rays in the game: `START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE`, read back
//! with `GET_SHAPE_TEST_RESULT_INCLUDING_MATERIAL`. Which `flags` and `options` hit the
//! world's static geometry only, and which material hashes are see-through, are the owner's
//! word from the in-game probes (B3, B4): this code takes them from the switch and guesses none.
use serde_json::{Value, json};

use super::bake::{Hit, Probe};
use crate::game::calls::{entity, vector};
use crate::game::{Game, native};

/// What the switch says the rays are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RayKind {
    pub(crate) flags: i64,
    pub(crate) options: i64,
    /// The material hashes sight goes through.
    pub(crate) see_through: Vec<u32>,
}

/// The game's rays, for one frame.
pub(crate) struct GameProbe<'a, 'b> {
    pub(crate) game: &'a Game<'b>,
    pub(crate) kind: &'a RayKind,
    /// Rays cast this frame.
    pub(crate) cast: usize,
    /// A native failed: the bake stops (what it found is not trusted).
    pub(crate) failed: bool,
}

/// The results of `GET_SHAPE_TEST_RESULT_INCLUDING_MATERIAL`: its return, then the hit, the
/// end, the normal, the material and the entity.
const HIT_AT: usize = 1;
const END_AT: usize = 2;
const MATERIAL_AT: usize = 4;
/// The `Entity` the rays ignore: none.
const NO_ENTITY: u128 = 0;

fn place(at: [f32; 3]) -> Value {
    json!({"x": at[0], "y": at[1], "z": at[2]})
}

impl Probe for GameProbe<'_, '_> {
    fn first_hit(&mut self, from: [f32; 3], to: [f32; 3]) -> Option<Hit> {
        if self.failed {
            return None;
        }
        self.cast += 1;
        let handle = self.game.int(
            native!("START_EXPENSIVE_SYNCHRONOUS_SHAPE_TEST_LOS_PROBE"),
            &[
                place(from),
                place(to),
                json!(self.kind.flags),
                entity(NO_ENTITY),
                json!(self.kind.options),
            ],
        );
        let Some(handle) = handle else {
            self.failed = true;
            return None;
        };
        let results = self.game.call(
            native!("GET_SHAPE_TEST_RESULT_INCLUDING_MATERIAL"),
            &[
                json!(handle),
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
            ],
        );
        let Some(results) = results else {
            self.failed = true;
            return None;
        };
        if results.get(HIT_AT).and_then(Value::as_bool) != Some(true) {
            return None;
        }
        let at = results.get(END_AT).and_then(vector)?;
        let material = results
            .get(MATERIAL_AT)
            .and_then(Value::as_i64)
            .map(|hash| hash as u32);
        Some(Hit {
            at,
            see_through: material.is_some_and(|material| self.kind.see_through.contains(&material)),
        })
    }
}
