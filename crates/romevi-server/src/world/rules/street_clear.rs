// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The places resources keep clear of the streets' pedestrians (`Streets.AddClearZone`): each
//! resource's by name, in every routing bucket, gone when it stops.
//!
//! Three things keep a place clear. The server refuses a pedestrian on foot a game proposes in
//! one (`World::settle_street`); it takes one of the streets' own that walked into one out of the
//! world (`Registry::maintain`); and every game in the world is told the places (the order
//! `streets`, its field `clear`), so that its own population leaves them. Nobody in a vehicle,
//! no player, and no ped of a resource or a street event is ever touched.

use romevi_session::entity::Kind;
use romevi_session::order::{ClearZone, MAX_CLEAR_ZONES};
use romevi_session::packet::Ambient;

use crate::world::World;

/// Why a place could not be kept clear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClearRefusal {
    /// It is no place that can be kept clear ([`ClearZone::is_zone`]).
    Shape,
    /// The server keeps [`MAX_CLEAR_ZONES`] for all resources already.
    Full,
}

impl<L> World<L> {
    /// `Streets.AddClearZone(name, zone)` (`Some`) or `Streets.RemoveClearZone(name)` (`None`)
    /// from `resource`: the same name replaces its place. Whether the name had a place before.
    pub(crate) fn set_street_clear(
        &mut self,
        resource: &str,
        name: &str,
        zone: Option<ClearZone>,
    ) -> Result<bool, ClearRefusal> {
        let key = (resource.to_owned(), name.to_owned());
        let had = self.street_clear.contains_key(&key);
        match zone {
            Some(zone) if !zone.is_zone() => return Err(ClearRefusal::Shape),
            Some(_) if !had && self.street_clear.len() >= MAX_CLEAR_ZONES => {
                return Err(ClearRefusal::Full);
            }
            Some(zone) => {
                self.street_clear.insert(key, zone);
            }
            None if !had => return Ok(false),
            None => {
                self.street_clear.remove(&key);
            }
        }
        self.street_clear_changed();
        Ok(had)
    }

    /// Resource `resource` stopped: its places are no longer kept clear.
    pub(crate) fn street_clear_stopped(&mut self, resource: &str) {
        let before = self.street_clear.len();
        self.street_clear.retain(|(owner, _), _| owner != resource);
        if self.street_clear.len() != before {
            self.street_clear_changed();
        }
    }

    /// `Streets.GetClearZones()`: `resource`'s places, by name.
    pub(crate) fn street_clear_zones(&self, resource: &str) -> Vec<(String, ClearZone)> {
        self.street_clear
            .iter()
            .filter(|((owner, _), _)| owner == resource)
            .map(|((_, name), zone)| (name.clone(), *zone))
            .collect()
    }

    /// Whether `proposal` is a pedestrian on foot in a place kept clear: one a game may not
    /// bring into the streets.
    pub(crate) fn street_kept_clear(&self, proposal: &Ambient) -> bool {
        proposal.kind == Kind::Ped.code()
            && proposal.seat.is_none()
            && self.entities.streets.kept_clear(proposal.position)
    }

    /// The places changed: the registry keeps them, and tells every game in the world at its
    /// next round, which is due at once.
    fn street_clear_changed(&mut self) {
        let zones = self.street_clear.values().copied().collect();
        self.entities.streets.keep_clear(zones);
        self.entities.hurry();
    }
}
