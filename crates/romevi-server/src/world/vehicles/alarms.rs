// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The car alarms that sound (protocol 45), and since when: what ends one the games no longer
//! speak of. Whether a vehicle's alarm sounds is in its detail
//! (`romevi_session::entity::VehicleDetail::alarm`); the rules are `world::rules::vehicles::alarm`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;

/// The longest an alarm sounds before the server ends it, whoever started it: longer than the
/// game's own alarm is expected to last (an in-game check measures that; this is about twice
/// it). It ends an alarm nobody simulates, or whose simulating game left before it said the end.
pub(crate) const ALARM_LONGEST: Duration = Duration::from_secs(90);

/// How near a player stands to a vehicle, in metres, when their game may say its alarm went
/// off: a break-in is at arm's length, a crash or a shot a little farther.
pub(crate) const ALARM_CLAIM_RANGE: f32 = 30.0;

/// The vehicles whose alarm sounds, and since when.
#[derive(Debug, Default)]
pub(crate) struct Alarms {
    since: BTreeMap<EntityId, Instant>,
}

impl Alarms {
    /// Vehicle `id`'s alarm sounds from `now`; one that already does keeps its start.
    pub(crate) fn started(&mut self, id: EntityId, now: Instant) {
        self.since.entry(id).or_insert(now);
    }

    /// Vehicle `id`'s alarm ended.
    pub(crate) fn ended(&mut self, id: EntityId) {
        self.since.remove(&id);
    }

    /// The vehicles whose alarm has sounded for [`ALARM_LONGEST`] or more at `now`.
    pub(crate) fn stale(&self, now: Instant) -> Vec<EntityId> {
        self.since
            .iter()
            .filter(|(_, since)| now.saturating_duration_since(**since) >= ALARM_LONGEST)
            .map(|(id, _)| *id)
            .collect()
    }

    /// Every vehicle whose alarm sounds.
    pub(crate) fn sounding(&self) -> Vec<EntityId> {
        self.since.keys().copied().collect()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.since.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u64) -> EntityId {
        EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE) + n).unwrap()
    }

    /// An alarm is stale only once it has sounded for the longest time, from its first start.
    #[test]
    fn an_alarm_is_stale_after_the_longest_time_from_its_first_start() {
        let now = Instant::now();
        let mut alarms = Alarms::default();
        alarms.started(id(1), now);
        alarms.started(id(1), now + ALARM_LONGEST / 2);
        assert!(
            alarms
                .stale(now + ALARM_LONGEST - Duration::from_millis(1))
                .is_empty()
        );
        assert_eq!(alarms.stale(now + ALARM_LONGEST), [id(1)]);
        assert_eq!(alarms.sounding(), [id(1)]);
    }

    /// An alarm that ended is neither stale nor sounding.
    #[test]
    fn an_ended_alarm_is_not_stale() {
        let now = Instant::now();
        let mut alarms = Alarms::default();
        alarms.started(id(1), now);
        alarms.started(id(2), now);
        alarms.ended(id(1));
        assert_eq!(alarms.stale(now + ALARM_LONGEST * 2), [id(2)]);
        alarms.ended(id(2));
        assert!(alarms.is_empty());
    }
}
