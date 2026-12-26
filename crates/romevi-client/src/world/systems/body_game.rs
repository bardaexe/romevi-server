// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The character step's calls to the game ([`super::body::Character`]).

use serde_json::{Value, json};

use super::body::Character;
use crate::game::{Game, native};

/// The game's local character, for one frame.
pub(super) struct GameCharacter<'g, 'a> {
    pub game: &'g Game<'a>,
}

impl Character for GameCharacter<'_, '_> {
    fn ped(&mut self) -> Option<Value> {
        self.game.ped()
    }

    fn drain(&mut self, ped: &Value) -> Option<f32> {
        self.game.float(
            native!("_GET_STAMINA_DEPLETION_MULTIPLIER"),
            std::slice::from_ref(ped),
        )
    }

    fn set_drain(&mut self, ped: &Value, drain: f32) -> bool {
        self.game.run(
            native!("_SET_STAMINA_DEPLETION_MULTIPLIER"),
            &[ped.clone(), json!(drain)],
        )
    }

    fn stamina(&mut self, ped: &Value) -> (Option<f32>, Option<f32>) {
        let maximum = self
            .game
            .float(native!("_GET_PED_MAX_STAMINA"), std::slice::from_ref(ped));
        let value = self
            .game
            .float(native!("_GET_PED_STAMINA"), std::slice::from_ref(ped));
        (value, maximum)
    }

    fn restore_stamina(&mut self, ped: &Value, amount: f32) {
        self.game.run(
            native!("_RESTORE_PED_STAMINA"),
            &[ped.clone(), json!(amount)],
        );
    }

    fn ability_enabled(&mut self, ped: &Value, slot: i64) -> bool {
        self.game.bool(
            native!("IS_SPECIAL_ABILITY_ENABLED"),
            &[ped.clone(), json!(slot)],
        )
    }

    fn set_ability_disabled(&mut self, ped: &Value, slot: i64, disabled: bool) -> bool {
        self.game.run(
            native!("_SPECIAL_ABILITY_SET_DISABLED"),
            &[ped.clone(), json!(slot), json!(disabled)],
        )
    }

    fn exists(&mut self, ped: &Value) -> bool {
        ped.as_str()
            .and_then(|guid| u128::from_str_radix(guid, 16).ok())
            .is_some_and(|guid| self.game.valid(guid))
    }
}
