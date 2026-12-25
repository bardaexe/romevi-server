// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' ammunition, the hub's side (`crate::world::ammo` holds the rules): read from the
//! world's database when a player's push stream opens, kept there as it changes, and what the
//! games' own worlds gave put to the resources.
use romevi_session::entity::EntityId;
use romevi_session::{Order, PlayerId};

use crate::app::Hub;
use crate::world::ammo::Gain;
use crate::world::decisions::Kept;
use crate::world::entities::Refusal;

impl Hub {
    /// The order that starts player `id`'s session with the ammunition the server has for them.
    pub(crate) fn ammo_order(&self, id: PlayerId) -> Option<Order> {
        let account = self.world(|world| {
            let closed = world.pouch_closed(id);
            let account = world.seats.get(&id)?.account.clone();
            account.filter(|_| closed)
        });
        let kept = account
            .zip(self.ammo.get())
            .map(|(account, store)| store.load(&account));
        let kept = match kept {
            Some(Ok(kept)) => kept,
            Some(Err(error)) => {
                warn!("server", "a player's ammunition could not be read: {error}");
                Vec::new()
            }
            None => Vec::new(),
        };
        let now = self.moment().now;
        self.world(|world| world.open_pouch(id, &kept, now))
    }

    /// Keep each account's ammunition in the world's database.
    pub(crate) fn keep_ammo(&self, pouches: &[Kept]) {
        let Some(store) = self.ammo.get() else {
            return;
        };
        for (account, rounds) in pouches {
            if let Err(error) = store.keep(account, rounds) {
                warn!(
                    "server",
                    "a player's ammunition could not be saved: {error}"
                );
            }
        }
    }

    /// Rounds the games' own worlds gave: put to the resources, which may let the player keep
    /// them. Without resources, or with too much waiting for them, they are taken back.
    pub(crate) fn put_gains(&self, gains: Vec<Gain>) {
        for gain in gains {
            let asked = self
                .resources
                .get()
                .is_some_and(|service| service.ammo(gain));
            if !asked {
                self.settle_gain(gain, false);
            }
        }
    }

    /// The resources answered `gain`.
    pub(crate) fn settle_gain(&self, gain: Gain, agreed: bool) {
        let now = self.moment().now;
        let decisions = self.world(|world| world.settle_gain(gain, agreed, now));
        self.dispatch(decisions);
    }

    /// `player:GiveAmmo` and `RemoveAmmo`: `by` rounds more, or fewer when negative.
    pub(crate) fn give_ammo(&self, id: PlayerId, weapon: u32, by: i64) -> Result<(), &'static str> {
        let now = self.moment().now;
        self.decide(|world| world.give_ammo(id, weapon, by, now))
    }

    /// `player:GetAmmo`: what `id` has for `weapon` now.
    pub(crate) fn ammo_now(&self, id: PlayerId, weapon: u32) -> Option<u32> {
        let now = self.moment().now;
        self.world(|world| {
            world.settle_ammo(id, now);
            world.ammo(id, weapon)
        })
    }

    /// `player:GetAllAmmo`: every type `id` has rounds of now.
    pub(crate) fn all_ammo_now(&self, id: PlayerId) -> Vec<(u32, u32)> {
        let now = self.moment().now;
        self.world(|world| {
            world.settle_ammo(id, now);
            world.all_ammo(id)
        })
    }

    /// `player:SetAmmo`.
    pub(crate) fn set_ammo(
        &self,
        id: PlayerId,
        weapon: u32,
        rounds: u32,
    ) -> Result<(), &'static str> {
        let now = self.moment().now;
        self.decide(|world| world.set_ammo(id, weapon, rounds, now))
    }

    /// `player:GiveWeapon` without a number of rounds.
    pub(crate) fn expect_load(&self, id: PlayerId, weapon: u32) {
        let now = self.moment().now;
        self.world(|world| world.expect_load(id, weapon, now));
    }

    /// `vehicle:SetWeaponAmmo`.
    pub(crate) fn set_vehicle_ammo(
        &self,
        id: EntityId,
        weapon: u32,
        rounds: Option<u32>,
    ) -> Result<(), Refusal> {
        self.world(|world| world.set_vehicle_ammo(id, weapon, rounds))
    }
}
