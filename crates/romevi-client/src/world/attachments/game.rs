// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's natives behind [`Armoury`]: the weapon in a ped's hand, its weapon object, and the
//! weapon object natives that put attachments on and take them off.

use romevi_game::entities::weapons::attachments::AttachmentList;
use romevi_session::PlayerId;
use serde_json::{Value, json};

use super::keep::Armoury;
use crate::game::{Game, entity, native};
use crate::world::registry;

/// The attach point of the weapon in hand, as the game's own scripts pass it to
/// `GET_CURRENT_PED_WEAPON_ENTITY_INDEX`.
const WEAPON_ATTACH_POINT_HAND: i64 = 0;
/// Bits in a cell: an entity is two cells, the low one first.
const CELL_BITS: u32 = 64;

pub(super) struct GameArmoury<'g, 'a> {
    game: &'g Game<'a>,
    me: Option<PlayerId>,
}

impl<'g, 'a> GameArmoury<'g, 'a> {
    pub(super) fn new(game: &'g Game<'a>, me: Option<PlayerId>) -> Self {
        Self { game, me }
    }

    /// `player`'s ped here: the local player's own, or their stand-in.
    fn ped(&self, player: PlayerId) -> Option<Value> {
        if self.me == Some(player) {
            return self.game.ped();
        }
        registry::stand_in(player).map(entity)
    }
}

/// An entity a native gave, as its two cells' number.
fn guid(value: &Value) -> Option<u128> {
    u128::from_str_radix(value.as_str()?, 16)
        .ok()
        .filter(|guid| *guid != 0)
}

impl Armoury for GameArmoury<'_, '_> {
    fn held(&mut self, player: PlayerId) -> Option<(u32, u128)> {
        let ped = self.ped(player)?;
        let weapon = self
            .game
            .call(
                native!("GET_CURRENT_PED_WEAPON"),
                &[ped.clone(), json!({"out": "int"}), json!(0), json!(false)],
            )?
            .get(1)?
            .as_i64()? as u32;
        let object = self.game.entity(
            native!("GET_CURRENT_PED_WEAPON_ENTITY_INDEX"),
            &[ped, json!(WEAPON_ATTACH_POINT_HAND)],
        )?;
        Some((weapon, guid(&object)?))
    }

    fn body(&self, player: PlayerId) -> Option<u128> {
        registry::stand_in(player)
    }

    fn is_on(&mut self, object: u128, key: u32) -> bool {
        self.game.valid(object)
            && self.game.bool(
                native!("_IS_WEAPON_MOD_ON_WEAPON_OBJECT"),
                &[entity(object), json!(key)],
            )
    }

    fn add(&mut self, object: u128, keys: &[u32]) {
        if !self.game.valid(object) {
            return;
        }
        let mut list = AttachmentList::new(keys);
        let cells = [object as u64, (object >> CELL_BITS) as u64, list.address()];
        // SAFETY: the third cell points at `list`, laid out as the native reads it, which lives
        // through the call; the first two are the entity, checked live just above.
        unsafe {
            self.game
                .raw(native!("_ADD_WEAPON_OBJECT_COMPONENTS"), &cells)
        };
    }

    fn remove(&mut self, object: u128, key: u32) {
        if self.game.valid(object) {
            self.game.run(
                native!("_REMOVE_WEAPON_OBJECT_COMPONENT"),
                &[entity(object), json!(key)],
            );
        }
    }
}
