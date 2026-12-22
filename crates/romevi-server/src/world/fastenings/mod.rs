// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players, objects and vehicles fastened to a player or a shared entity (`player:AttachTo`,
//! `object:AttachTo`, `vehicle:AttachTo`): the table by subject,
//! what may be fastened (no cycle, at most [`MAX_DEPTH`] deep), the orders that tell the games
//! (`Order::Fastened`) and why a fastening ended ([`Ended`]). Pure: the world's rules
//! (`crate::world::rules`) check the places and buckets and call it.

mod rules;
#[cfg(test)]
mod tests;

pub(crate) use rules::Fastenings;

use std::time::Duration;

/// The longest chain of fastenings: a player carried by one carried by another, and so on.
pub(crate) const MAX_DEPTH: usize = 8;
/// The farthest apart a player and their target may be when they are fastened, in metres.
pub(crate) const MAX_REACH: f32 = 50.0;
/// How long after a fastening ends the player's motion is still taken as carried (not judged
/// for speed): their game takes them off the target and they land where it was.
pub(crate) const CARRIED_GRACE: Duration = Duration::from_secs(2);
/// The event resources hear when a fastening ends (`Player.OnDetached`).
pub(crate) const PLAYER_DETACHED: &str = "romevi:playerDetached";
/// The event resources hear when an entity's fastening ends (`Entity.OnDetached`): `{entity,
/// target, reason}`.
pub(crate) const ENTITY_DETACHED: &str = "romevi:entityDetached";
/// How often the fastened entities are looked at: their targets' places and ends.
pub(crate) const FOLLOW_EVERY: Duration = Duration::from_millis(100);

/// How a player is fastened: at `bone` of the target (the game's bone tag or name hash; 0 for
/// its origin), `offset` metres and `rotation` degrees in that bone's space, colliding with
/// nothing unless `collision`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct How {
    pub(crate) bone: u32,
    pub(crate) offset: [f32; 3],
    pub(crate) rotation: [f32; 3],
    pub(crate) collision: bool,
}

/// Why a fastening ended, as `Player.OnDetached` hears it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    /// A resource let them go.
    Detached,
    /// The target was deleted, or its player left.
    TargetGone,
    /// The target (a player or a ped) died.
    TargetDied,
    /// They and the target are no longer in one routing bucket.
    Bucket,
    /// A resource spawned them.
    Spawned,
    /// A resource moved them or put them in a vehicle.
    Moved,
}

impl Ended {
    /// The word resources hear.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Detached => "detached",
            Self::TargetGone => "target-gone",
            Self::TargetDied => "target-died",
            Self::Bucket => "bucket",
            Self::Spawned => "spawned",
            Self::Moved => "moved",
        }
    }
}
