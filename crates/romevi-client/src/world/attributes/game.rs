// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's natives behind [`Character`]: the player's ped and the `ATTRIBUTE` natives that
//! read a rank, set a base rank and put one back to its default.

use serde_json::{Value, json};

use super::keep::Character;
use crate::game::{Game, entity, native};

pub(super) struct GameCharacter<'g, 'a> {
    game: &'g Game<'a>,
}

impl<'g, 'a> GameCharacter<'g, 'a> {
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

impl Character for GameCharacter<'_, '_> {
    fn ped(&mut self) -> Option<u128> {
        let ped = guid(&self.game.ped()?)?;
        self.game.valid(ped).then_some(ped)
    }

    fn rank(&mut self, ped: u128, attribute: u8) -> Option<i64> {
        self.game.int(
            native!("GET_ATTRIBUTE_RANK"),
            &[entity(ped), json!(attribute)],
        )
    }

    fn set(&mut self, ped: u128, attribute: u8, rank: u8) {
        self.game.run(
            native!("SET_ATTRIBUTE_BASE_RANK"),
            &[entity(ped), json!(attribute), json!(rank)],
        );
    }

    fn reset(&mut self, ped: u128, attribute: u8) {
        self.game.run(
            native!("_SET_ATTRIBUTE_BASE_RANK_TO_DEFAULT"),
            &[entity(ped), json!(attribute)],
        );
    }
}
