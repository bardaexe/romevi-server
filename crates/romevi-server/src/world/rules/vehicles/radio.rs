// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Car radios (`romevi_session::radio`): the station the driver's game says its player tuned
//! (`vehicle.radio`), and the station a resource tunes. Both are kept in the vehicle's detail,
//! which the views carry to every game near; nothing is ordered.
use romevi_session::entity::{Detail, EntityId, Kind, VehicleDetail};
use romevi_session::{DRIVER, Error, radio};

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::Refusal;
use crate::world::roster::Requester;

impl<L> World<L> {
    /// `vehicle.radio`: the driver of shared vehicle `entity` tuned its radio to `station`. Taken
    /// only from the game whose player is at its wheel, and only for a station of the game's or
    /// off ([`radio::reportable`]); anything else is let go without an answer, as the game asks
    /// again when its station changes.
    pub(crate) fn tuned_radio(
        &mut self,
        member: &Requester,
        (entity, station): (u32, u32),
    ) -> Result<Decisions, Error> {
        let held = self
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection);
        if !held {
            return Err(Error::Key);
        }
        let driving = self
            .entities
            .seat_of(member.id)
            .filter(|(id, seat)| id.get() == entity && *seat == DRIVER);
        if let Some((id, _)) = driving
            && radio::reportable(station)
        {
            // A wreck or an entity of another kind refuses it: nothing to tell.
            let _ = self.set_radio(id, station);
        }
        Ok(Decisions::default())
    }

    /// The station vehicle `id`'s radio plays: [`radio::UNKNOWN`] when nothing was decided.
    pub(crate) fn radio_of(&self, id: EntityId) -> Option<u32> {
        self.entities
            .get(id)
            .filter(|entity| entity.kind == Kind::Vehicle)
            .map(|entity| entity.detail.radio())
    }

    /// `vehicle:SetRadioStation`: tune vehicle `id`'s radio to `station` (any of
    /// `romevi_session::radio`'s, [`radio::UNKNOWN`] to leave it to the games again).
    pub(crate) fn set_radio(&mut self, id: EntityId, station: u32) -> Result<(), Refusal> {
        if self.radio_of(id).is_none() {
            return Err(Refusal::Unknown);
        }
        self.entities.set_detail(id, |detail| {
            *detail = Detail::vehicle(VehicleDetail {
                radio: station,
                ..detail.vehicle_detail()
            })
        })
    }
}
