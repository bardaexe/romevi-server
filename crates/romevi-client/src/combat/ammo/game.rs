// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's ammunition behind [`Quiver`]: the natives that read and set a ped's rounds by type.
//!
//! Seen in the game (2026-12-25): the count by type holds the clip too, as [`keep`](super::keep)
//! takes it to; a count can be raised with any reason, never past the most the game has for the type
//! (100 for the service pistol), and lowered only with one of four ([`USED`]). A gun that is given
//! fills them up by itself. A ped takes no ammunition for a weapon it does not have, the game says;
//! what the weapon takes is asked of the weapon then. `_REMOVE_ALL_PED_AMMO` takes nothing away.
use serde_json::{Value, json};

use super::keep::Quiver;
use crate::game::{Game, native};

/// The reason `SET_PED_AMMO_BY_TYPE` is given: rounds that were used, the hash of `USED`. The game's
/// function that takes from an inventory (`+0x11FC840`) does nothing for any reason but this,
/// `DROPPED` (0x8C646009), `GIVEN` (0x931119C0) and `MELEE` (0x3B8F078A).
const USED: u32 = 0x518E_5C1C;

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
        let own = self.game.int(
            native!("GET_PED_AMMO_TYPE_FROM_WEAPON"),
            &[ped, json!(weapon)],
        );
        // The rounds are ordered before the weapon is in the player's hands.
        own.filter(|ammo| *ammo != 0)
            .or_else(|| {
                let of_weapon = native!("_GET_AMMO_RECOMMENDED_TYPE_FOR_WEAPON");
                self.game.int(of_weapon, &[json!(weapon)])
            })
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
                &[ped, json!(ammo), json!(rounds), json!(USED)],
            );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_is_the_hash_of_its_name() {
        assert_eq!(USED, romevi_natives::joaat("USED"));
    }
}
