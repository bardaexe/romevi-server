// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The place types and game systems of one player's game (`player:SetGameSystem`): what a
//! resource set for them alone, kept with their seat ([`crate::app::SeatLink::game_systems`]) and
//! laid over the owner's switches in what their game is sent.
use crate::app::Hub;
use crate::world::{decisions::Decisions, features};
use romevi_session::PlayerId;

/// Why a player's game system was not set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// No player of this id is here.
    Gone,
    /// The name is no place type and no game system: the closest that is.
    Unknown { closest: &'static str },
}

impl Hub {
    /// What player `id`'s game is told exists: the owner's switches, with what resources set for
    /// this player laid over them. The owner's alone when no such player is here.
    pub(crate) fn features_for(&self, id: PlayerId) -> features::Features {
        let owner = self.features();
        let overrides = self.world(|lobby| {
            lobby
                .seats
                .get(&id)
                .map(|seat| seat.link.game_systems.clone())
        });
        overrides.map_or(owner, |overrides| owner.with(&overrides))
    }

    /// Turn place type or game system `name` on or off in player `id`'s game alone, or (`None`)
    /// give it back to the owner's switch. Their game is sent its features again at once.
    pub(crate) fn set_game_system(
        &self,
        id: PlayerId,
        name: &str,
        on: Option<bool>,
    ) -> Result<(), Refused> {
        let name = features::overridable(name).ok_or(Refused::Unknown {
            closest: features::closest_overridable(name),
        })?;
        self.decide(|lobby| {
            let seat = lobby.seats.get_mut(&id).ok_or(Refused::Gone)?;
            match on {
                Some(on) => seat.link.game_systems.insert(name, on),
                None => seat.link.game_systems.remove(name),
            };
            Ok(Decisions {
                worlds: vec![id],
                ..Decisions::default()
            })
        })
    }
}

#[cfg(test)]
mod tests;
