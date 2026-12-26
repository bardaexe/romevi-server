// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How often entities change hands. A hand-over is seen: the new game goes on from what it knew. Something
//! that goes back and forth between games jumps for everyone, and nothing else tells of it. So each minute's
//! hand-overs are counted, and the log says when one entity had more than a few.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::EntityId;

use super::{Happening, Registry};

/// What is counted together.
const COUNTED_FOR: Duration = Duration::from_secs(60);
/// More than this many a minute for one entity is a fault, not a player coming or going.
const MOST_A_MINUTE: u32 = 6;

/// The hand-overs of one minute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Minute {
    /// All of them.
    pub(crate) all: u32,
    /// How many entities changed hands.
    pub(crate) entities: usize,
    /// The one that did most often, and how often.
    pub(crate) most: Option<(EntityId, u32)>,
}

impl Minute {
    /// Whether something went back and forth.
    pub(crate) fn unsteady(&self) -> bool {
        self.most.is_some_and(|(_, times)| times > MOST_A_MINUTE)
    }

    /// Said in the log: a warning when something went back and forth, else only for who asks for detail.
    pub(super) fn say(&self) {
        let Some((id, times)) = self.most else { return };
        let (all, entities) = (self.all, self.entities);
        if self.unsteady() {
            warn!(
                "server",
                "entity {id} changed hands {times} times in the last minute: it goes back and forth between \
                 players' games ({all} hand-overs of {entities} entities in all)"
            );
        } else {
            debug!(
                "server",
                "{all} hand-overs of {entities} entities in the last minute, {times} at most of one ({id})"
            );
        }
    }
}

/// The count of the minute that runs.
#[derive(Clone, Debug, Default)]
pub(super) struct Hands {
    since: Option<Instant>,
    times: BTreeMap<EntityId, u32>,
}

impl Hands {
    /// Counts `handed`, what changed hands at `now`. The minute before, once it is over.
    pub(super) fn count(&mut self, handed: &[EntityId], now: Instant) -> Option<Minute> {
        let since = *self.since.get_or_insert(now);
        let over = now.saturating_duration_since(since) >= COUNTED_FOR;
        let minute = over.then(|| {
            self.since = Some(now);
            let times = std::mem::take(&mut self.times);
            Minute {
                all: times.values().sum(),
                entities: times.len(),
                most: times.into_iter().max_by_key(|(_, times)| *times),
            }
        });
        for entity in handed {
            *self.times.entry(*entity).or_default() += 1;
        }
        minute
    }
}

impl Registry {
    /// What `happenings` gave to a game: not a vehicle, with who is in it, that went to the player who
    /// drives it now. They took the wheel, however often drivers change.
    pub(super) fn handed(&self, happenings: &[Happening]) -> Vec<EntityId> {
        let to_its_driver = |id: EntityId, to: PlayerId| {
            self.unit_of(id)
                .iter()
                .filter_map(|member| self.entities.get(member))
                .any(|entity| entity.player_driver() == Some(to))
        };
        happenings
            .iter()
            .filter_map(|happening| match happening {
                Happening::Simulator {
                    entity,
                    to: Some(to),
                    ..
                } if !to_its_driver(*entity, *to) => Some(*entity),
                _ => None,
            })
            .collect()
    }
}
