// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which games may host an event now, and what each is told.
use std::time::Instant;

use romevi_session::PlayerId;
use romevi_session::order::{MAX_HELD_EVENTS, WorldEvents};

use super::{Events, Kind, Refusal, Rules, Zones};

/// The kinds of event that are on for one player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kinds {
    pub(crate) crimes: bool,
    pub(crate) encounters: bool,
    pub(crate) police: bool,
    pub(crate) robberies: bool,
    pub(crate) activities: bool,
}

impl Kinds {
    pub(crate) fn allows(self, kind: Kind) -> bool {
        match kind {
            Kind::Crimes => self.crimes,
            Kind::Encounters => self.encounters,
            Kind::Police => self.police,
            Kind::Robberies => self.robberies,
            Kind::Activities => self.activities,
        }
    }
}

/// A player in the world, as the events' rules need them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Asker {
    pub(crate) id: PlayerId,
    pub(crate) bucket: u32,
    pub(crate) at: [f32; 3],
    /// Their routing bucket has a population, and takes what games propose.
    pub(crate) open: bool,
    /// Their game populates the street cell they stand in, and the bucket is open.
    pub(crate) populates: bool,
    /// Their game was heard from lately.
    pub(crate) heard: bool,
    pub(crate) kinds: Kinds,
}

impl Events {
    /// `player`'s game says, each time it connects, whether its build is known. What it was told before is told again.
    pub(crate) fn supports(&mut self, player: PlayerId, supported: bool) {
        self.hosts.entry(player).or_default().supported = supported;
        self.told.remove(&player);
    }

    /// Whether `asker`'s game may host an event where the player stands, whichever it is.
    pub(super) fn may_host(
        &self,
        asker: &Asker,
        (rules, zones): (&Rules, &Zones),
        now: Instant,
    ) -> Result<(), Refusal> {
        let host = self.hosts.get(&asker.id).copied().unwrap_or_default();
        if !host.supported {
            return Err(Refusal::Build);
        }
        if !rules.on {
            return Err(Refusal::Off);
        }
        if !asker.populates || !asker.heard || self.hosted_by(asker.id).is_some() {
            return Err(Refusal::NotHost);
        }
        let resting = |ended: Instant| now.saturating_duration_since(ended) < rules.cooldown;
        if host.rested.is_some_and(resting) {
            return Err(Refusal::Cooldown);
        }
        if self.in_bucket(asker.bucket).count() >= rules.limit {
            return Err(Refusal::Limit);
        }
        if zones.hold(asker.at) {
            return Err(Refusal::Zone);
        }
        Ok(())
    }

    /// What `asker`'s game is to be told now; none when it knows.
    fn word(
        &mut self,
        asker: &Asker,
        (rules, zones): (&Rules, &Zones),
        now: Instant,
    ) -> Option<WorldEvents> {
        let word = WorldEvents {
            may_host: self.may_host(asker, (rules, zones), now).is_ok(),
            held: self
                .in_bucket(asker.bucket)
                .take(MAX_HELD_EVENTS)
                .map(|running| (running.program.hash, running.entry))
                .collect(),
            entities: rules.entities,
        };
        if self.told.get(&asker.id) == Some(&word) {
            return None;
        }
        self.told.insert(asker.id, word.clone());
        Some(word)
    }

    /// What each game that can host is to be told now: only what changed.
    pub(crate) fn words(
        &mut self,
        askers: &[Asker],
        rules: (&Rules, &Zones),
        now: Instant,
    ) -> Vec<(PlayerId, WorldEvents)> {
        askers
            .iter()
            .filter(|asker| self.hosts.get(&asker.id).is_some_and(|host| host.supported))
            .copied()
            .collect::<Vec<_>>()
            .iter()
            .filter_map(|asker| Some((asker.id, self.word(asker, rules, now)?)))
            .collect()
    }

    /// Whether a round has nothing to do: the events are off, none runs, and each game that can
    /// host was told so. Then nobody's place is looked at for them.
    pub(crate) fn at_rest(&self, rules: &Rules) -> bool {
        let off = WorldEvents {
            may_host: false,
            held: Vec::new(),
            entities: rules.entities,
        };
        let mut hosts = self.hosts.iter().filter(|(_, host)| host.supported);
        !rules.on
            && self.running.is_empty()
            && hosts.all(|(player, _)| self.told.get(player) == Some(&off))
    }

    /// Forget the games of players who left the server (`here` says who did not).
    pub(crate) fn forget_gone(&mut self, here: impl Fn(PlayerId) -> bool) {
        self.hosts.retain(|player, _| here(*player));
        self.told.retain(|player, _| here(*player));
    }
}
