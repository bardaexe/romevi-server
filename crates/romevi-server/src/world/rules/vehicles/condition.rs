// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's broken parts, which the server keeps in its detail (protocol 34): doors torn off,
//! tyres burst and windows gone, and how often it was repaired.
//!
//! The game that simulates the vehicle says what broke (`vehicle.condition`); its readings only
//! add parts, so a game that just took the car over and has not broken its copy yet mends
//! nothing. A reading made before the last repair names an older repair count and is let go. A
//! resource sets the parts (`vehicle:SetCondition`) or repairs the car (`vehicle:Repair`): a part
//! that comes back does so with the whole car, which is a repair, counted, with its engine and
//! body health full. Each change of the parts is told to the resources
//! (`romevi:vehicleConditionChanged`).
//!
//! None of these changes raises the vehicle's generation: the simulating game is never made to
//! take the whole body up, which would set a moving car back. The views' detail is the targeted
//! word: every game, the simulating one too, breaks or repairs those parts on its live copy
//! (`romevi-client` `world/vehicles/condition.rs`), and its reports carry its motion on.
use romevi_session::condition::{DOORS, VehicleCondition, WHEELS, WINDOWS};
use romevi_session::entity::{EntityId, FULL_HEALTH};
use serde_json::{Value, json};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::roster::Requester;
use crate::world::vehicles::{CONDITION_CHANGED, event};

/// The numbers of the bits set in `mask`, below `count`, rising.
fn indexes(mask: u16, count: u8) -> Vec<u8> {
    (0..count).filter(|n| mask & (1 << n) != 0).collect()
}

/// `condition`'s parts as resources hear them: each list the game's indexes, rising.
fn parts(condition: &VehicleCondition) -> Value {
    json!({
        "doorsOff": indexes(u16::from(condition.doors_off), DOORS),
        "tyresBurst": indexes(u16::from(condition.tyres_burst), WHEELS),
        "windowsGone": indexes(condition.windows_gone, WINDOWS),
    })
}

impl<L> World<L> {
    /// Vehicle `id`'s condition, when it is there and no wreck (a wreck stays one).
    fn mendable(&self, id: EntityId) -> Result<VehicleCondition, Refusal> {
        let held = self.vehicle_state(id).ok_or(Refusal::Unknown)?.condition;
        if self.entities.get(id).is_some_and(|entity| entity.dead()) {
            return Err(Refusal::Destroyed);
        }
        Ok(held)
    }

    /// Vehicle `id`'s condition was `previous` and is `condition`, for every game; the resources
    /// are told when its parts changed.
    fn put_condition(
        &mut self,
        id: EntityId,
        (previous, condition): (VehicleCondition, VehicleCondition),
    ) -> Result<Decisions, Refusal> {
        self.edit_vehicle_state(id, |vehicle| vehicle.condition = condition)?;
        let mut decisions = Decisions::default();
        let (before, after) = (parts(&previous), parts(&condition));
        if before != after {
            let body = json!({"vehicle": id.get(), "condition": after, "previous": before});
            decisions
                .resources
                .extend(event(CONDITION_CHANGED, body).map(|event| (0, event)));
        }
        Ok(decisions)
    }

    /// Vehicle `id` is repaired and then has `broken`'s parts broken: the repair is counted, and
    /// the health the server keeps is full, without a new generation (the simulating game's own
    /// repair fills its copy's, and its reports follow).
    fn mend(
        &mut self,
        id: EntityId,
        (previous, broken): (VehicleCondition, VehicleCondition),
    ) -> Result<Decisions, Refusal> {
        let condition = VehicleCondition {
            repairs: previous.repairs.wrapping_add(1),
            ..broken
        };
        self.entities.decide_body(id, |body| {
            body.engine = FULL_HEALTH;
            body.body = FULL_HEALTH;
        })?;
        self.put_condition(id, (previous, condition))
    }

    /// `vehicle:SetCondition`: exactly `broken`'s parts (its repair count aside) of vehicle `id`
    /// are broken in every game. When a held part is not among them the car is repaired first.
    pub(crate) fn set_condition(
        &mut self,
        id: EntityId,
        broken: VehicleCondition,
    ) -> Result<Decisions, Refusal> {
        if !broken.valid() {
            return Err(Refusal::State);
        }
        let held = self.mendable(id)?;
        if !held.broke(&broken).whole() {
            return self.mend(id, (held, broken));
        }
        let condition = held.with(&broken);
        self.put_condition(id, (held, condition))
    }

    /// `vehicle:Repair`: no part of vehicle `id` is broken and its health is full, in every game.
    /// Counted also on a whole car: its dents go too.
    pub(crate) fn repair_vehicle(&mut self, id: EntityId) -> Result<Decisions, Refusal> {
        let held = self.mendable(id)?;
        self.mend(id, (held, VehicleCondition::default()))
    }

    /// `vehicle.condition`: the game that simulates vehicle `entity` has `reading`'s parts broken,
    /// read under its repair count. Taken only from that game, for parts there are, under the
    /// held repair count and not of a wreck or an invincible vehicle; the parts are added to the held ones. Anything else
    /// is let go without an answer, as the game says it again.
    pub(crate) fn read_condition(
        &mut self,
        member: &Requester,
        (entity, reading): (u32, VehicleCondition),
    ) -> Result<Decisions, romevi_session::Error> {
        let Some(id) = self.simulated_by(member, entity) else {
            return Ok(Decisions::default());
        };
        let Ok(held) = self.mendable(id) else {
            return Ok(Decisions::default());
        };
        if self.vehicle_state(id).is_some_and(|state| state.invincible) {
            return Ok(Decisions::default());
        }
        if !reading.valid() || reading.repairs != held.repairs || reading.broke(&held).whole() {
            return Ok(Decisions::default());
        }
        let grown = held.with(&reading);
        Ok(self.put_condition(id, (held, grown)).unwrap_or_default())
    }
}
