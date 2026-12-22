// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's natives behind [`Body`]: invincibility on the local ped and the local player, and
//! freezing an entity in place.

use serde_json::{Value, json};

use super::keep::{Body, Here};
use crate::game::local::Reading;
use crate::game::{Game, entity, native};

pub(super) struct GameBody<'g, 'a> {
    game: &'g Game<'a>,
}

impl<'g, 'a> GameBody<'g, 'a> {
    pub(super) fn new(game: &'g Game<'a>) -> Self {
        Self { game }
    }
}

/// An entity a native gave, as its two cells' number.
fn guid(value: &Value) -> Option<u128> {
    u128::from_str_radix(value.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

/// The local ped the frame read, and the vehicle the player drives.
pub(super) fn here(reading: &Reading) -> Here {
    let drives = reading.ride.is_some_and(|ride| ride.drives());
    Here {
        ped: guid(&reading.ped),
        driven: reading.vehicle.as_ref().filter(|_| drives).and_then(guid),
    }
}

impl Body for GameBody<'_, '_> {
    fn invincible(&mut self, ped: u128, on: bool) {
        if !self.game.valid(ped) {
            return;
        }
        self.game
            .run(native!("SET_ENTITY_INVINCIBLE"), &[entity(ped), json!(on)]);
        if let Some(player) = self.game.int(native!("PLAYER_ID"), &[]) {
            self.game.run(
                native!("SET_PLAYER_INVINCIBLE"),
                &[json!(player), json!(on)],
            );
        }
    }

    fn freeze(&mut self, entity_id: u128, on: bool) {
        if self.game.valid(entity_id) {
            self.game.run(
                native!("FREEZE_ENTITY_POSITION"),
                &[entity(entity_id), json!(on)],
            );
        }
    }
}
