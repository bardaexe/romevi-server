// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The place types and game systems resources set for one player or one routing bucket
//! (`player:SetGameSystem`, `bucket:SetGameSystem`): the world keeps each resource's rules
//! ([`crate::world::features::rules`]), laid over the owner's switches in what each game is
//! sent.
use crate::app::Hub;
use crate::world::features::{self, rules::Scope};
use crate::world::rules::systems::Refused;
use romevi_session::PlayerId;

impl Hub {
    /// The setting that `name` goes by while nothing sets it, and whether that makes it on now;
    /// none when `name` goes by none.
    pub(crate) fn followed(&self, name: &str) -> Option<(&'static str, bool)> {
        let on = self.features().switch(name)?;
        features::follows::follows(name).then_some((features::follows::LEADER, on))
    }

    /// What player `id`'s game is told exists: the owner's switches, with their bucket's and
    /// their own rules laid over them. The owner's alone when no such player is here.
    pub(crate) fn features_for(&self, id: PlayerId) -> features::Features {
        let owner = self.features();
        let overrides = self.world(|lobby| {
            lobby
                .seats
                .contains_key(&id)
                .then(|| lobby.system_overrides(id))
        });
        overrides.map_or(owner, |overrides| owner.with(&overrides))
    }

    /// What a game in routing bucket `bucket` is told when its player has no rule of their own.
    pub(crate) fn features_in_bucket(&self, bucket: u32) -> features::Features {
        let overrides = self.world(|lobby| lobby.bucket_overrides(bucket));
        self.features().with(&overrides)
    }

    /// `resource` turns place type or game system `name` on or off in `scope` (a player or a
    /// routing bucket), or (`None`) takes its rule back. The games it reaches are sent their
    /// features again at once.
    pub(crate) fn set_game_system(
        &self,
        resource: &str,
        scope: Scope,
        name: &str,
        on: Option<bool>,
    ) -> Result<(), Refused> {
        let sky = self.sky_now();
        self.decide(|lobby| lobby.set_game_system(resource, (scope, name, on), sky))
    }
}

#[cfg(test)]
mod tests;
