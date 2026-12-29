// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a vehicle has fitted, paint and livery among it (`crate::world::vehicles::parts`): changed by
//! resources, and read by the game that simulates the vehicle, where a player may have changed it in
//! one of the game's own shops.
//!
//! Each change goes two ways. The games that said they can fit everything (`vehicle.parts.support`)
//! are told all of it (the order `vehicleParts`); every other game is told what resources gave the
//! vehicle (`crate::world::vehicles::looks`), as before.
use romevi_session::entity::{EntityId, Kind};
use romevi_session::vehicle_parts::FittedReading;
use romevi_session::{Error, Order, PlayerId, VehicleLook};
use serde_json::json;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::roster::Requester;
use crate::world::vehicles::parts::{Change, Read, orders};
use crate::world::vehicles::{PARTS_CHANGED, event};

impl<L> World<L> {
    /// `vehicle:SetParts`: vehicle `id` looks like `look` (checked); what an earlier look had and this
    /// one leaves out comes off.
    pub(crate) fn set_vehicle_look(
        &mut self,
        id: EntityId,
        look: VehicleLook,
    ) -> Result<Decisions, Refusal> {
        self.vehicle(id)?;
        look.check().map_err(|_| Refusal::State)?;
        let mut off = self.given_parts(id);
        off.retain(|part| !look.parts.contains(part));
        let change = Change {
            preset: look.preset,
            on: look.parts.clone(),
            off,
        };
        let told = self.vehicle_looks.set(id, look);
        Ok(self.changed_parts(id, &change, told))
    }

    /// `vehicle:ClearParts`: vehicle `id` has no look of a resource's; what resources fitted comes off.
    pub(crate) fn clear_vehicle_look(&mut self, id: EntityId) -> Result<Decisions, Refusal> {
        self.vehicle(id)?;
        let change = Change {
            off: self.given_parts(id),
            ..Change::default()
        };
        let told = self.vehicle_looks.clear(id);
        Ok(self.changed_parts(id, &change, told))
    }

    /// `vehicle:AddParts`, `RemoveParts`, `SetPaint` and `SetLivery`: these go on vehicle `id` and
    /// these come off, everything else on it stays.
    pub(crate) fn change_vehicle_parts(
        &mut self,
        id: EntityId,
        (on, off): (Vec<u32>, Vec<u32>),
    ) -> Result<Decisions, Refusal> {
        self.vehicle(id)?;
        let before = self.vehicle_looks.get(id).cloned().unwrap_or_default();
        let mut given = before.clone();
        given
            .parts
            .retain(|part| !off.contains(part) && !on.contains(part));
        given.parts.extend(&on);
        let told = if given.preset == 0 && given.parts.is_empty() {
            self.vehicle_looks.clear(id)
        } else {
            given.check().map_err(|_| Refusal::Limit)?;
            self.vehicle_looks.set(id, given)
        };
        let change = Change { preset: 0, on, off };
        Ok(self.changed_parts(id, &change, told))
    }

    /// `vehicle:SetLivery`: vehicle `id` wears livery `part` on `layer`, or none.
    pub(crate) fn set_vehicle_livery(
        &mut self,
        id: EntityId,
        (layer, part): (usize, Option<u32>),
    ) -> Result<Decisions, Refusal> {
        self.vehicle(id)?;
        let worn = self
            .vehicle_parts
            .liveries(id)
            .and_then(|liveries| liveries.get(layer).copied())
            .filter(|worn| *worn != 0 && Some(*worn) != part);
        let change = (Vec::from_iter(part), Vec::from_iter(worn));
        let decisions = self.change_vehicle_parts(id, change)?;
        self.vehicle_parts
            .set_livery(id, layer, part.unwrap_or_default());
        Ok(decisions)
    }

    /// Vehicle `id`, just made, has these parts, as it was put away with them.
    pub(crate) fn restore_vehicle_parts(
        &mut self,
        id: EntityId,
        (preset, parts): (u32, Vec<u32>),
    ) -> Result<Decisions, Refusal> {
        self.vehicle(id)?;
        self.vehicle_parts.restore(id, preset, parts);
        let mut decisions = Decisions::default();
        self.tell_parts(id, &mut decisions);
        Ok(decisions)
    }

    /// `vehicle.parts`: the game that simulates a vehicle read everything on it. Taken only from that
    /// game, and only when it has a resource's last change; anything else is let go without an answer,
    /// as the game reads again. A part a resource gave that a player replaced is no longer given.
    pub(crate) fn read_parts(
        &mut self,
        member: &Requester,
        reading: FittedReading,
    ) -> Result<Decisions, Error> {
        let mut decisions = Decisions::default();
        let Some(id) = self.simulated_by(member, reading.entity) else {
            return Ok(decisions);
        };
        match self.vehicle_parts.read(id, reading) {
            Read::Refused => return Ok(decisions),
            Read::Changed { gone, new } if !gone.is_empty() || !new.is_empty() => {
                self.vehicle_looks.forget_parts(id, &gone);
                let body = json!({"vehicle": id.get(), "added": new, "removed": gone});
                decisions
                    .resources
                    .extend(event(PARTS_CHANGED, body).map(|event| (member.id.get(), event)));
            }
            Read::Settled | Read::Changed { .. } => {}
        }
        // The game that read it is told too: until then it says it again.
        self.tell_parts(id, &mut decisions);
        Ok(decisions)
    }

    /// `vehicle.parts.support` from `member`'s game: it is told what every vehicle it shows has.
    pub(crate) fn parts_support(&mut self, member: &Requester) -> Result<Decisions, Error> {
        let seat = self
            .seats
            .get_mut(&member.id)
            .filter(|seat| seat.connection == member.connection)
            .ok_or(Error::Key)?;
        seat.fits_parts = true;
        let mut decisions = Decisions::default();
        for order in orders(&self.vehicle_parts.all()) {
            decisions.orders.push((member.id, order));
        }
        Ok(decisions)
    }

    /// Whether `player`'s game said it can fit everything on a vehicle.
    pub(crate) fn fits_parts(&self, player: PlayerId) -> bool {
        self.seats.get(&player).is_some_and(|seat| seat.fits_parts)
    }

    /// The parts resources gave vehicle `id`.
    fn given_parts(&self, id: EntityId) -> Vec<u32> {
        self.vehicle_looks
            .get(id)
            .map(|look| look.parts.clone())
            .unwrap_or_default()
    }

    /// `change` on vehicle `id`, told to the games that fit everything; `looks` to every other.
    fn changed_parts(&mut self, id: EntityId, change: &Change, looks: Option<Order>) -> Decisions {
        let mut decisions = Decisions::default();
        if let Some(order) = looks {
            decisions.order(self.games_that_fit(false), &order);
        }
        if self.vehicle_parts.change(id, change) {
            self.tell_parts(id, &mut decisions);
        }
        decisions
    }

    fn tell_parts(&self, id: EntityId, decisions: &mut Decisions) {
        let told: Vec<_> = self.vehicle_parts.told(id).into_iter().collect();
        for order in orders(&told) {
            decisions.order(self.games_that_fit(true), &order);
        }
    }

    /// The players whose games said they fit everything, or the others.
    fn games_that_fit(&self, fit: bool) -> Vec<PlayerId> {
        self.seats
            .iter()
            .filter(|(_, seat)| seat.fits_parts == fit)
            .map(|(player, _)| *player)
            .collect()
    }

    /// Shared vehicle `id`, or why not.
    fn vehicle(&self, id: EntityId) -> Result<(), Refusal> {
        match self.entities.get(id) {
            Some(entity) if entity.kind == Kind::Vehicle => Ok(()),
            _ => Err(Refusal::Unknown),
        }
    }
}
