// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The skies resources hold for one player (`player:SetSkyHold`): a time of day that stands
//! still, and a weather when the resource named one, laid over their bucket's sky in what their
//! game is sent. The bucket's own sky does not change, and nobody else sees the hold.
//!
//! Each resource has at most one hold per player. The newest resource's shows; a resource that
//! asks again keeps its place and gives new values. A hold goes when its resource lets go or
//! stops, and when the player's seat is freed.
use std::collections::BTreeMap;

use romevi_session::PlayerId;

use super::Sky;

/// The most resources that hold one player's sky at once.
pub(crate) const MAX_SKY_HOLDS: usize = 16;

/// Why a resource's hold is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HoldRefused {
    /// No such player is here.
    Gone,
    /// [`MAX_SKY_HOLDS`] other resources hold the player's sky already.
    Full,
}

impl HoldRefused {
    /// What a script is told: the reason `gone`, or the error of a full player.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Gone => "gone",
            Self::Full => "a player's sky is held by at most 16 resources at once",
        }
    }
}

/// One resource's hold of a player's sky: the time of day (seconds after midnight) their clock
/// stands at, and the weather's key they see; none keeps their bucket's weather.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    pub seconds: u32,
    pub weather: Option<u32>,
}

impl Held {
    /// `sky` as a held player sees it: the clock standing at the held time, at the bucket's
    /// speed once it runs again; the held weather at once, or the bucket's with its change under
    /// way.
    pub(crate) fn over(self, sky: Sky) -> Sky {
        let (weather, blend) = match self.weather {
            Some(weather) => (weather, None),
            None => (sky.weather, sky.blend),
        };
        Sky {
            seconds: self.seconds,
            weather,
            frozen: true,
            blend,
            speed: sky.speed,
        }
    }
}

/// The holds of every player who has one, each player's oldest first.
#[derive(Debug, Default)]
pub(crate) struct SkyHolds {
    players: BTreeMap<PlayerId, Vec<(String, Held)>>,
}

impl SkyHolds {
    /// `resource`'s hold of `player`'s sky, or none to let go of it: whether what `player`
    /// sees changed. Refused when the player is held by [`MAX_SKY_HOLDS`] other resources.
    pub(crate) fn set(
        &mut self,
        player: PlayerId,
        resource: &str,
        held: Option<Held>,
    ) -> Result<bool, HoldRefused> {
        let before = self.top(player);
        match held {
            Some(held) => self.hold(player, resource, held)?,
            None => self.release(player, resource),
        }
        Ok(self.top(player) != before)
    }

    /// `resource` holds `player`'s sky at `held`: in its place when it held it already, last
    /// otherwise.
    fn hold(&mut self, player: PlayerId, resource: &str, held: Held) -> Result<(), HoldRefused> {
        let holds = self.players.entry(player).or_default();
        if let Some((_, kept)) = holds.iter_mut().find(|(name, _)| name == resource) {
            *kept = held;
            return Ok(());
        }
        if holds.len() >= MAX_SKY_HOLDS {
            return Err(HoldRefused::Full);
        }
        holds.push((resource.to_owned(), held));
        Ok(())
    }

    /// `resource` lets go of `player`'s sky.
    fn release(&mut self, player: PlayerId, resource: &str) {
        if let Some(holds) = self.players.get_mut(&player) {
            holds.retain(|(name, _)| name != resource);
            if holds.is_empty() {
                self.players.remove(&player);
            }
        }
    }

    /// The hold `player` sees: the newest resource's.
    pub(crate) fn top(&self, player: PlayerId) -> Option<Held> {
        let holds = self.players.get(&player)?;
        holds.last().map(|(_, held)| *held)
    }

    /// `resource`'s own hold of `player`'s sky.
    pub(crate) fn of(&self, player: PlayerId, resource: &str) -> Option<Held> {
        let holds = self.players.get(&player)?;
        let (_, held) = holds.iter().find(|(name, _)| name == resource)?;
        Some(*held)
    }

    /// `resource` stopped: its holds go. The players whose sky that changed, by id.
    pub(crate) fn stopped(&mut self, resource: &str) -> Vec<PlayerId> {
        let held: Vec<PlayerId> = self.players.keys().copied().collect();
        held.into_iter()
            .filter(|player| self.set(*player, resource, None) == Ok(true))
            .collect()
    }

    /// `player`'s seat was freed: every hold of theirs goes.
    pub(crate) fn forget(&mut self, player: PlayerId) {
        self.players.remove(&player);
    }
}

#[cfg(test)]
mod tests;
