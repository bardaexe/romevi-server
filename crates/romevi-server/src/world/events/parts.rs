// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who takes part in an event: each player once, by the first of what they did.
use std::time::Instant;

use romevi_session::PlayerId;

use super::{Asker, Events, of};
use crate::world::entities::{self, Entity, Registry};

/// A player this near one of an event's own takes part in it, in metres.
const NEAR: f32 = 15.0;

/// How a player came to take part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum How {
    /// They came near one of its people, vehicles or things.
    Near,
    /// They hurt one of its people, or were hurt by one.
    Hit,
    /// They sat in one of its vehicles.
    Vehicle,
}

impl How {
    /// Its name, for resources.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Near => "near",
            Self::Hit => "hit",
            Self::Vehicle => "vehicle",
        }
    }
}

/// The events `asker` takes part in by where they are: in one of its vehicles, or near one of
/// its own.
pub(crate) fn beside(registry: &Registry, asker: &Asker) -> Vec<(u32, How)> {
    let sits_in = registry
        .seat_of(asker.id)
        .and_then(|(vehicle, _)| registry.get(vehicle)?.event())
        .map(|event| (event, How::Vehicle));
    let near = registry
        .near(asker.at, NEAR)
        .filter(|entity| entity.bucket == asker.bucket)
        .filter(|entity| super::accept::distance(entity.position(), asker.at) <= NEAR)
        .filter_map(Entity::event)
        .map(|event| (event, How::Near));
    sits_in.into_iter().chain(near).collect()
}

/// The players who hurt a person of event `id` since `since`.
pub(crate) fn attackers(registry: &Registry, id: u32, since: Instant) -> Vec<PlayerId> {
    of(registry, id)
        .filter_map(|entity| entity.life.last_hurt)
        .filter(|(_, _, at)| *at >= since)
        .map(|(attacker, _, _)| PlayerId::new(attacker))
        .filter(|attacker| !entities::is_ped(*attacker))
        .collect()
}

impl Events {
    /// `player` takes part in event `id`: whether that is new, and the event runs.
    pub(crate) fn take_part(&mut self, id: u32, player: PlayerId, how: How) -> bool {
        let Some(running) = self.running.get_mut(&id).filter(|running| running.accepted) else {
            return false;
        };
        let new = !running.parts.contains_key(&player);
        if new {
            running.parts.insert(player, how);
        }
        new
    }
}
