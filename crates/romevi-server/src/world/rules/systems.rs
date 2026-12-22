// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resources' rules for place types and game systems (`crate::world::features::rules`): set
//! for one player or one routing bucket, taken back, and gone with their resource. Each change
//! sends the games it reaches their features again.
use std::collections::BTreeSet;
use std::time::Instant;

use romevi_session::PlayerId;

use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::features::{self, Overrides, rules::Scope};
use crate::world::routing::Sky;

/// Why a game-system rule was not set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// No player of this id is here.
    Gone,
    /// The name is no place type and no game system: the closest that is.
    Unknown { closest: &'static str },
}

impl<L> World<L> {
    /// What `player`'s game is told over the owner's switches: their bucket's rules, then their
    /// own.
    pub(crate) fn system_overrides(&self, player: PlayerId) -> Overrides {
        let bucket = self.entities.routing.bucket_of(player);
        self.system_rules.for_player(player, bucket)
    }

    /// What a game in `bucket` with no rule of its player's own is told over the owner's
    /// switches.
    pub(crate) fn bucket_overrides(&self, bucket: u32) -> Overrides {
        self.system_rules.of(Scope::Bucket(bucket))
    }

    /// `resource` turns place type or game system `name` on or off in `scope`, or (`None`)
    /// takes its rule back. A bucket is opened, as by any of its settings (`zero`, bucket 0's
    /// sky now, is what a bucket opened starts with).
    pub(crate) fn set_game_system(
        &mut self,
        resource: &str,
        (scope, name, on): (Scope, &str, Option<bool>),
        (zero, now): (Sky, Instant),
    ) -> Result<Decisions, Refused> {
        let name = features::overridable(name).ok_or(Refused::Unknown {
            closest: features::closest_overridable(name),
        })?;
        match scope {
            Scope::Player(id) if !self.seats.contains_key(&id) => return Err(Refused::Gone),
            Scope::Player(_) => {}
            Scope::Bucket(bucket) => {
                self.entities.routing.open(bucket, zero, now);
            }
        }
        let mut decisions = Decisions::default();
        if self.system_rules.set(resource, scope, name, on) {
            decisions.worlds = self.reached_by(&BTreeSet::from([scope]));
        }
        Ok(decisions)
    }

    /// `resource` stopped: its game-system rules go, and the games they reached are sent their
    /// features again.
    pub(crate) fn system_rules_stopped(&mut self, resource: &str, decisions: &mut Decisions) {
        let changed = self.system_rules.stopped(resource);
        decisions.worlds.extend(self.reached_by(&changed));
    }

    /// The players whose games `scopes` reach: each player named, and everyone in each bucket.
    fn reached_by(&self, scopes: &BTreeSet<Scope>) -> Vec<PlayerId> {
        self.seats
            .keys()
            .copied()
            .filter(|id| {
                let bucket = self.entities.routing.bucket_of(*id);
                scopes.contains(&Scope::Player(*id)) || scopes.contains(&Scope::Bucket(bucket))
            })
            .collect()
    }
}
