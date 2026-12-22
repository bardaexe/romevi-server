// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game started an event: whether the server takes it.
use std::time::Instant;

use super::{Asker, Events, Program, Rules, Running, Zones, program};

/// Why the server did not take an event, as the code its game is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Refusal {
    /// The owner has the street events off.
    Off = 1,
    /// This kind is off for the player or their bucket.
    Kind = 2,
    /// The player's game may not host now: out of the world, not the one that populates where
    /// they stand, or it hosts one already.
    NotHost = 3,
    /// Another game runs this event at this place.
    Held = 4,
    /// As many as may run in the bucket run already.
    Limit = 5,
    /// Another event runs too near.
    Spacing = 6,
    /// The game hosted one a moment ago.
    Cooldown = 7,
    /// The player stands in a zone kept free of events.
    Zone = 8,
    /// A resource refused it.
    Resource = 9,
    /// No event the server knows, or one that is not on.
    Unknown = 10,
    /// The game's build is not known.
    Build = 11,
}

impl Refusal {
    /// Its name, for the console.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Kind => "kind off",
            Self::NotHost => "not the host",
            Self::Held => "place taken",
            Self::Limit => "limit",
            Self::Spacing => "spacing",
            Self::Cooldown => "cooldown",
            Self::Zone => "free zone",
            Self::Resource => "a resource",
            Self::Unknown => "unknown",
            Self::Build => "game build",
        }
    }
}

/// What a game began, as it reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Start {
    /// The game's own number for it.
    pub(crate) reference: u32,
    pub(crate) program: u32,
    pub(crate) entry: u32,
}

impl Events {
    /// Whether the event of `start` may run in `asker`'s game: the first reason it may not, the
    /// owner's switches first, then who hosts, then the place.
    pub(crate) fn check(
        &self,
        asker: &Asker,
        start: Start,
        (rules, zones): (&Rules, &Zones),
        now: Instant,
    ) -> Result<&'static Program, Refusal> {
        if !rules.on {
            return Err(Refusal::Off);
        }
        let program = program(start.program)
            .filter(|program| program.may_run())
            .ok_or(Refusal::Unknown)?;
        if !asker.kinds.allows(program.kind) {
            return Err(Refusal::Kind);
        }
        if self
            .in_bucket(asker.bucket)
            .any(|other| other.program.hash == start.program && other.entry == start.entry)
        {
            return Err(Refusal::Held);
        }
        self.may_host(asker, (rules, zones), now)?;
        let near = |other: &Running| distance(other.at, asker.at) < rules.spacing;
        if self.in_bucket(asker.bucket).any(near) {
            return Err(Refusal::Spacing);
        }
        Ok(program)
    }

    /// Take the event of `start`, which [`check`](Self::check) let through: its id.
    pub(crate) fn accept(
        &mut self,
        asker: &Asker,
        start: Start,
        program: &'static Program,
        now: Instant,
    ) -> u32 {
        self.issued = self.issued.wrapping_add(1).max(1);
        let running = Running {
            reference: start.reference,
            program,
            entry: start.entry,
            host: asker.id,
            bucket: asker.bucket,
            started: now,
            at: asker.at,
            far_since: None,
            silent_since: None,
        };
        self.running.insert(self.issued, running);
        self.issued
    }

    /// Count a start refused for `why`.
    pub(crate) fn refuse(&mut self, why: Refusal) {
        *self.refused.entry(why).or_default() += 1;
    }
}

/// How far two places are apart, in metres.
pub(super) fn distance(one: [f32; 3], other: [f32; 3]) -> f32 {
    let [x, y, z] = std::array::from_fn(|axis| one[axis] - other[axis]);
    x.hypot(y).hypot(z)
}
