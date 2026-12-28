// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whose a vehicle is, and whom it takes in: the key an owner goes by, who is here under one,
//! and the players a vehicle turns away (`personalvehicle:SetAccess`).

use std::collections::BTreeSet;

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use crate::world::World;
use crate::world::money::account_key;

/// What the key of a player without a portal account starts with; no account has it.
const PASSING: char = '#';

/// The key of `player`: their portal account's, or one that holds while they are here.
pub(crate) fn owner_key(player: PlayerId, account: Option<&str>) -> String {
    account
        .and_then(account_key)
        .map_or_else(|| format!("{PASSING}{}", player.get()), str::to_owned)
}

/// Whether `key` is an account's: what it owns may be kept.
pub(crate) fn lasting(key: &str) -> bool {
    account_key(key).is_some()
}

impl<L> World<L> {
    /// The key of `player`; none when they have no seat.
    pub(crate) fn owner_key(&self, player: PlayerId) -> Option<String> {
        let seat = self.seats.get(&player)?;
        Some(owner_key(player, seat.account.as_deref()))
    }

    /// The keys of everyone who has a seat.
    pub(crate) fn owner_keys(&self) -> BTreeSet<String> {
        self.seats
            .iter()
            .map(|(player, seat)| owner_key(*player, seat.account.as_deref()))
            .collect()
    }

    /// Who is here under `key`.
    pub(crate) fn player_of_key(&self, key: &str) -> Option<PlayerId> {
        self.seats
            .iter()
            .find(|(player, seat)| owner_key(**player, seat.account.as_deref()) == key)
            .map(|(player, _)| *player)
    }

    /// Whether vehicle `id` does not take `player` in. One who sits in it already stays, and
    /// changes seats.
    pub(super) fn turned_away(&self, player: PlayerId, id: EntityId) -> bool {
        let Some(admitted) = self.entities.get(id).and_then(|it| it.admitted.as_ref()) else {
            return false;
        };
        let inside = self
            .entities
            .seat_of(player)
            .is_some_and(|(entity, _)| entity == id);
        !inside
            && self
                .owner_key(player)
                .is_none_or(|key| !admitted.contains(&key))
    }
}
