// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's ammunition behind [`Quiver`]: the natives that read and set a ped's rounds by type.
//!
//! Three things are still to be seen in the game: whether the count by type holds the clip too, as
//! [`keep`](super::keep) takes it to; what the last argument of `SET_PED_AMMO_BY_TYPE` has to be;
//! and whether `_REMOVE_ALL_PED_AMMO` leaves the weapons in place.
use serde_json::{Value, json};

use super::keep::Quiver;
use crate::game::{Game, native};

/// The reason `SET_PED_AMMO_BY_TYPE` is given: none. The game's own reasons are not known yet.
const NO_REASON: u32 = 0;

pub(super) struct GameQuiver<'g, 'a> {
    game: &'g Game<'a>,
    ped: Option<Value>,
}

impl<'g, 'a> GameQuiver<'g, 'a> {
    pub(super) fn new(game: &'g Game<'a>) -> Self {
        Self {
            game,
            ped: game.ped(),
        }
    }
}

impl Quiver for GameQuiver<'_, '_> {
    fn in_hand(&mut self) -> Option<u32> {
        let ped = self.ped.clone()?;
        let weapon = self
            .game
            .call(
                native!("GET_CURRENT_PED_WEAPON"),
                &[ped, json!({"out": "int"}), json!(0), json!(false)],
            )?
            .get(1)?
            .as_i64()? as u32;
        Some(weapon).filter(|weapon| *weapon != 0)
    }

    fn type_of(&mut self, weapon: u32) -> Option<u32> {
        let ped = self.ped.clone()?;
        self.game
            .int(
                native!("GET_PED_AMMO_TYPE_FROM_WEAPON"),
                &[ped, json!(weapon)],
            )
            .map(|ammo| ammo as u32)
    }

    fn rounds(&mut self, ammo: u32) -> Option<u32> {
        let ped = self.ped.clone()?;
        let rounds = self
            .game
            .int(native!("GET_PED_AMMO_BY_TYPE"), &[ped, json!(ammo)])?;
        u32::try_from(rounds).ok()
    }

    fn set(&mut self, ammo: u32, rounds: u32) {
        if let Some(ped) = self.ped.clone() {
            self.game.run(
                native!("SET_PED_AMMO_BY_TYPE"),
                &[ped, json!(ammo), json!(rounds), json!(NO_REASON)],
            );
        }
    }

    fn empty(&mut self) {
        if let Some(ped) = self.ped.clone() {
            self.game.run(native!("_REMOVE_ALL_PED_AMMO"), &[ped]);
        }
    }

    fn no_endless(&mut self) {
        let Some(ped) = self.ped.clone() else {
            return;
        };
        if self.game.bool(
            native!("VI_GET_PED_INFINITE_AMMO_CLIP"),
            std::slice::from_ref(&ped),
        ) {
            self.game.run(
                native!("SET_PED_INFINITE_AMMO_CLIP"),
                &[ped.clone(), json!(false)],
            );
        }
        if self.game.bool(
            native!("VI_GET_PED_INFINITE_RESERVE_AMMO"),
            std::slice::from_ref(&ped),
        ) {
            self.game.run(
                native!("VI_SET_PED_INFINITE_RESERVE_AMMO"),
                &[ped, json!(false)],
            );
        }
    }
}
