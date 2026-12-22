// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Spectators: the players a resource made watch the world from a feed of its choosing
//! (`player:Spectate`), and what each feed follows.
//!
//! - **The feed.** A fixed place (and what it looks at), another player, or a shared entity. The
//!   server keeps where the feed was last found ([`Spectator::at`]), so a feed whose player
//!   left or whose entity went stays where it was.
//! - **The body.** The spectator's own body stays parked where it was: its pose is still theirs
//!   (`player:GetPosition`), but the rules that pick a game near a place leave them out, and what
//!   their game is sent follows the feed (`crate::world::rules::spectators`).
//! - **Who holds it.** One resource at a time: the one that made them a spectator moves the
//!   feed and lets them go; it lets go of all its spectators when it stops. A game that
//!   reconnects starts outside the world again, as no spectator.
//!
//! Pure rules: no clock, no sending.

use std::collections::BTreeMap;

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

#[cfg(test)]
mod tests;

/// What a spectator's feed shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Feed {
    /// From a fixed place, looking at `look` (level and north without one).
    Point {
        at: [f32; 3],
        look: Option<[f32; 3]>,
    },
    /// Following another player.
    Player(PlayerId),
    /// Following a shared entity.
    Entity(EntityId),
}

/// One spectator.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spectator {
    /// The resource that made them one.
    pub(crate) owner: String,
    pub(crate) feed: Feed,
    /// Where the feed was last found: a fixed place's own, a followed one's last place.
    pub(crate) at: [f32; 3],
}

/// Why a resource's call about a spectator was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Another resource holds this spectator.
    NotYours,
    /// The player, or the player or entity to follow, is not here.
    Gone,
    /// The player is not in the world (not spawned, or their game not in free roam).
    NotSpawned,
    /// What to follow is in another routing bucket.
    Bucket,
    /// What to follow is the player themselves, or a spectator.
    Unwatchable,
}

/// Every spectator, by player.
#[derive(Debug, Default)]
pub(crate) struct Spectators {
    by_player: BTreeMap<PlayerId, Spectator>,
}

impl Spectators {
    /// Player `id`'s spectating, if they are a spectator.
    pub(crate) fn get(&self, id: PlayerId) -> Option<&Spectator> {
        self.by_player.get(&id)
    }

    /// Whether player `id` is a spectator.
    pub(crate) fn is(&self, id: PlayerId) -> bool {
        self.by_player.contains_key(&id)
    }

    /// `owner` makes player `id` a spectator of `feed`, found at `at` now, or moves their feed.
    /// Whether they were none before. Refused while another resource holds them.
    pub(crate) fn set(
        &mut self,
        id: PlayerId,
        owner: &str,
        (feed, at): (Feed, [f32; 3]),
    ) -> Result<bool, Refused> {
        if self.held_by_other(id, owner) {
            return Err(Refused::NotYours);
        }
        let spectator = Spectator {
            owner: owner.to_owned(),
            feed,
            at,
        };
        Ok(self.by_player.insert(id, spectator).is_none())
    }

    /// `owner` lets player `id` go. Whether they were a spectator. Refused while another
    /// resource holds them.
    pub(crate) fn stop(&mut self, id: PlayerId, owner: &str) -> Result<bool, Refused> {
        if self.held_by_other(id, owner) {
            return Err(Refused::NotYours);
        }
        Ok(self.by_player.remove(&id).is_some())
    }

    /// The feed of player `id` was found at `at` now.
    pub(crate) fn found(&mut self, id: PlayerId, at: [f32; 3]) {
        if let Some(spectator) = self.by_player.get_mut(&id) {
            spectator.at = at;
        }
    }

    /// Resource `owner` stopped: the players it held are let go, in id order.
    pub(crate) fn stopped(&mut self, owner: &str) -> Vec<PlayerId> {
        let held: Vec<PlayerId> = self
            .by_player
            .iter()
            .filter(|(_, spectator)| spectator.owner == owner)
            .map(|(id, _)| *id)
            .collect();
        for id in &held {
            self.by_player.remove(id);
        }
        held
    }

    /// Player `id` left, or their game reconnected: they are no spectator any more. Those who
    /// follow them stay where they last saw them.
    pub(crate) fn forget(&mut self, id: PlayerId) {
        self.by_player.remove(&id);
    }

    fn held_by_other(&self, id: PlayerId, owner: &str) -> bool {
        self.by_player
            .get(&id)
            .is_some_and(|spectator| spectator.owner != owner)
    }
}
