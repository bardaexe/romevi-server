// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What is in a vehicle's tank. The server holds it ([`VehicleDetail::fuel`]) and the views carry it
//! to every game, so the next game that simulates the vehicle goes on from there.
//!
//! The game that simulates a vehicle says its level (`vehicle.fuel`). The first level said is what
//! the vehicle starts with. After that a lower one is taken, at most as fast as engines may use
//! fuel here ([`FULL_TANK_LASTS`], times the owner's `vehicle_fuel_use`), and a higher one never:
//! the order `tank` puts the server's level back. A tank rises only by the server's word: a fill-up
//! it took (`super::fill_up`) or a resource's (`vehicle:SetFuel`).
//!
//! [`VehicleDetail::fuel`]: romevi_session::entity::VehicleDetail::fuel
use std::time::{Duration, Instant};

use romevi_session::Order;
use romevi_session::entity::EntityId;
use romevi_session::fuel::{FUEL_STEPS, fuel_level, fuel_steps};
use romevi_session::order::Tank;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::roster::Requester;

/// How long a full tank lasts at least where vehicles use the game's own amount: far less than an
/// engine needs to empty one, so that a tank that was shot may run empty too.
pub(crate) const FULL_TANK_LASTS: Duration = Duration::from_secs(60);

/// What a game said of a vehicle's tank.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reading {
    pub entity: u32,
    /// 0.0 empty to 1.0 full.
    pub level: f32,
    /// What the tank takes when it is empty.
    pub litres: u16,
}

/// The most steps a tank loses in `elapsed` where vehicles use `fuel_use` times the game's own.
fn most_used(elapsed: Duration, fuel_use: f32) -> u8 {
    let tanks = elapsed.as_secs_f32() / FULL_TANK_LASTS.as_secs_f32() * fuel_use;
    // Clamped to a whole tank, so it fits.
    (tanks.clamp(0.0, 1.0) * f32::from(FUEL_STEPS)) as u8
}

impl<L> World<L> {
    /// What the server holds of vehicle `id`'s tank, in steps.
    pub(super) fn fuel(&self, id: EntityId) -> Option<u8> {
        self.vehicle_state(id)?.fuel
    }

    /// Vehicle `id`'s tank holds `steps` from `now` on.
    pub(super) fn put_fuel(
        &mut self,
        id: EntityId,
        steps: u8,
        now: Instant,
    ) -> Result<(), Refusal> {
        self.edit_vehicle_state(id, |vehicle| vehicle.fuel = Some(steps))?;
        if let Some(entity) = self.entities.get_mut(id) {
            entity.tank.since = Some(now);
        }
        Ok(())
    }

    /// The word to `member`'s game that vehicle `id`'s tank holds what the server has.
    pub(super) fn fuel_again(&self, member: romevi_session::PlayerId, id: EntityId) -> Decisions {
        let mut decisions = Decisions::default();
        if let Some(steps) = self.fuel(id) {
            let tank = Tank {
                entity: id.get(),
                level: fuel_level(steps),
            };
            decisions.order([member], &Order::Tank(tank));
        }
        decisions
    }

    /// `vehicle:SetFuel`: vehicle `id`'s tank holds `level` (0.0 empty to 1.0 full).
    pub(crate) fn set_fuel(
        &mut self,
        id: EntityId,
        level: f32,
        now: Instant,
    ) -> Result<(), Refusal> {
        let steps = fuel_steps(level).ok_or(Refusal::State)?;
        self.put_fuel(id, steps, now)
    }

    /// `vehicle.fuel`: the game that simulates a vehicle read its tank. Taken only from that game;
    /// `fuel_use` is the owner's `vehicle_fuel_use`.
    pub(crate) fn read_fuel(
        &mut self,
        member: &Requester,
        reading: Reading,
        fuel_use: f32,
        now: Instant,
    ) -> Decisions {
        let mut decisions = Decisions::default();
        let Some(id) = self.simulated_by(member, reading.entity) else {
            return decisions;
        };
        let Some(said) = fuel_steps(reading.level) else {
            return decisions;
        };
        self.hear_litres(member, id, reading.litres);
        let watch = self.entities.get(id).map(|entity| entity.tank);
        let watch = watch.unwrap_or_default();
        match self.fuel(id) {
            None => {
                let _ = self.put_fuel(id, said, now);
            }
            // The price of the fill-up is for the level it began at.
            Some(_) if watch.filling.is_some() => {}
            Some(held) if said > held => decisions = self.fuel_again(member.id, id),
            Some(held) => {
                let elapsed = watch
                    .since
                    .map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
                let level = said.max(held.saturating_sub(most_used(elapsed, fuel_use)));
                if level != held {
                    let _ = self.put_fuel(id, level, now);
                }
            }
        }
        decisions
    }

    /// `member`'s game says what vehicle `id`'s tank takes: its account's word for the model.
    fn hear_litres(&mut self, member: &Requester, id: EntityId, litres: u16) {
        let model = self.entities.get(id).map(|entity| entity.model);
        let account = self
            .seats
            .get(&member.id)
            .and_then(|seat| seat.account.as_deref());
        if let (Some(model), Some(account)) = (model, account) {
            self.known_models.tanks.said(model, account, litres);
        }
    }
}
