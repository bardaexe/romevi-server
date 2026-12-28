// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's own Repair at its gas stations (protocol 50). The player buys it in the station's
//! menu, at the game's price, from the game's own money: that payment reaches the server as any
//! other change the game makes to its money (`money.moved`, booked and saved as a spend), with no
//! rule of its own here. What this rule judges is the repair: the game that saw it says so
//! (`vehicle.repaired`), and the server decides from what it knows itself whether it counts.
//!
//! It counts when the place type `gas_stations` and the game system `vehicle_repair_service` are
//! both on for the player, the vehicle is there and no wreck, it stands still at a station of the
//! server's own list with the player in it or beside it, in their routing bucket, and it was not
//! repaired there within [`REPAIR_EVERY`]. The game need not simulate the vehicle: the buyer may
//! stand beside a car another game simulates. A repair that counts is the server's own mend, as
//! `vehicle:Repair` makes it: the repair count rises, so every game repairs its copy, and the
//! resources hear of the parts that came back. One that does not count gets no answer: the
//! buyer's game breaks its copy again.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::features::Overrides;
use crate::world::roster::Requester;

/// The place type the stations are.
pub(crate) const GAS_STATIONS: &str = "gas_stations";
/// The game system of the stations' Repair.
pub(crate) const REPAIR_SERVICE: &str = "vehicle_repair_service";
/// The shortest time between two repairs of one vehicle that count at a station: one purchase
/// that more than one game saw, or said again, is one repair.
pub(crate) const REPAIR_EVERY: Duration = Duration::from_secs(10);

/// The owner's switches the stations' Repair needs, before a resource's rule for one player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct StationRepair {
    /// The place type `gas_stations`.
    pub(crate) stations: bool,
    /// The game system `vehicle_repair_service`.
    pub(crate) service: bool,
}

impl StationRepair {
    /// The two switches as `switch` gives each by its name; one it does not know is off.
    pub(crate) fn of(switch: impl Fn(&str) -> Option<bool>) -> Self {
        Self {
            stations: switch(GAS_STATIONS).unwrap_or(false),
            service: switch(REPAIR_SERVICE).unwrap_or(false),
        }
    }

    /// Whether a repair at a station may count.
    pub(crate) fn open(self) -> bool {
        self.stations && self.service
    }

    /// These switches with one player's `overrides` laid over them.
    fn with(self, overrides: &Overrides) -> Self {
        Self {
            stations: overrides
                .get(GAS_STATIONS)
                .copied()
                .unwrap_or(self.stations),
            service: overrides
                .get(REPAIR_SERVICE)
                .copied()
                .unwrap_or(self.service),
        }
    }
}

impl<L> World<L> {
    /// `vehicle.repaired`: `member`'s game says the game's own Repair at a station mended
    /// `entity`; `open` is whether both switches are on for that player. Mended for every game
    /// when it counts; nothing otherwise.
    pub(crate) fn judge_repair_service(
        &mut self,
        member: &Requester,
        entity: u32,
        open: bool,
        now: Instant,
    ) -> Decisions {
        let held = self
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection && seat.left.is_none());
        let Some(id) = EntityId::new(u64::from(entity)) else {
            return Decisions::default();
        };
        if !held || !open || !self.serviced_at_station(member.id, id, now) {
            return Decisions::default();
        }
        let Ok(decisions) = self.repair_vehicle(id) else {
            return Decisions::default();
        };
        if let Some(vehicle) = self.entities.get_mut(id) {
            vehicle.tank.repaired = Some(now);
        }
        decisions
    }

    /// Whether vehicle `id` may be repaired at a station for `player` at `now`: a vehicle, no
    /// wreck, in their bucket, standing at a station with them beside it, and not repaired there
    /// lately.
    fn serviced_at_station(&self, player: PlayerId, id: EntityId, now: Instant) -> bool {
        let Some(vehicle) = self.entities.get(id) else {
            return false;
        };
        let lately = vehicle
            .tank
            .repaired
            .is_some_and(|at| now.saturating_duration_since(at) < REPAIR_EVERY);
        self.vehicle_state(id).is_some()
            && !lately
            && self.entities.bucket_of(player) == vehicle.bucket
            && self.beside_a_pump(player, id)
    }

    /// Whether a rise of vehicle `id`'s health that `player`'s game reports may be a repair
    /// bought at a station, whose own word (`vehicle.repaired`) is still on the way: the
    /// stations' Repair is open for them (`owner`'s switches with their rules over them) and the
    /// car stands at a station with them beside it. Such a rise is not said as a game's own
    /// repair (`vehicle_repair_from_game`); it is still kept to what the server gave when that
    /// rule refuses it.
    pub(crate) fn repair_at_station_likely(
        &self,
        player: PlayerId,
        id: EntityId,
        owner: StationRepair,
    ) -> bool {
        owner.open()
            && owner.with(&self.system_overrides(player)).open()
            && self.beside_a_pump(player, id)
    }
}
