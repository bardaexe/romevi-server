// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's natives behind [`Body`]: invincibility on the local ped and the local player,
//! freezing an entity in place, and the game's own handcuffs.

use romevi_session::action::DEAD;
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

/// The local ped the frame read, the vehicle the player drives, and whether they are dead.
pub(super) fn here(reading: &Reading) -> Here {
    let drives = reading.ride.is_some_and(|ride| ride.drives());
    Here {
        ped: guid(&reading.ped),
        driven: reading.vehicle.as_ref().filter(|_| drives).and_then(guid),
        dead: reading.flags & DEAD != 0,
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

    fn cuffed(&mut self, ped: u128) -> Option<bool> {
        if !self.game.valid(ped) {
            return None;
        }
        self.game
            .call(native!("IS_PED_CUFFED"), &[entity(ped)])?
            .first()
            .and_then(Value::as_bool)
    }

    fn cuff(&mut self, ped: u128, on: bool) {
        if !self.game.valid(ped) {
            return;
        }
        let native = if on {
            native!("CUFF_PED")
        } else {
            native!("UNCUFF_PED")
        };
        self.game.run(native, &[entity(ped)]);
    }
}
