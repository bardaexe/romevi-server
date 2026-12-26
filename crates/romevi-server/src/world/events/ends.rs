// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How an event ends: its host says so, or the server ends it.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use super::accept::distance;
use super::{Asker, Events, Rules, Running, Zones, of};
use crate::world::entities::Registry;

/// An event whose host is farther than this from where it began, in metres, for
/// [`ABANDONED_AFTER`], is over: a script that waits for its player would hold the host for good.
pub(crate) const ABANDONED_DISTANCE: f32 = 400.0;
pub(crate) const ABANDONED_AFTER: Duration = Duration::from_secs(60);
/// A host not heard from for this long has left its event.
pub(crate) const HOST_SILENT: Duration = Duration::from_secs(10);

/// Why an event ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EndReason {
    /// Its script came to its end.
    Finished,
    /// The owner, a resource or a rule of the server ended it.
    Cancelled,
    /// Its host left the server, the bucket or the world.
    HostLeft,
    /// It ran into a zone kept free of events.
    Zone,
    /// A resource did not let it start.
    Refused,
}

impl EndReason {
    /// Its name, for resources, the host's game and the console.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Finished => "finished",
            Self::Cancelled => "cancelled",
            Self::HostLeft => "host-left",
            Self::Zone => "zone",
            Self::Refused => "refused",
        }
    }
}

impl Events {
    /// Event `id` is over at `now`: it, if it ran. Its host rests from now.
    pub(crate) fn end(&mut self, id: u32, now: Instant) -> Option<Running> {
        let running = self.running.remove(&id)?;
        // One that never started costs its game no rest.
        if let Some(host) = self
            .hosts
            .get_mut(&running.host)
            .filter(|_| running.accepted)
        {
            host.rested = Some(now);
        }
        self.remember(id, &running, now);
        Some(running)
    }

    /// The event `player`'s game numbered `reference`, when it hosts it.
    pub(crate) fn of_reference(&self, player: PlayerId, reference: u32) -> Option<u32> {
        self.hosted_by(player)
            .filter(|(_, running)| running.reference == reference)
            .map(|(id, _)| id)
    }

    /// The events that must end now, and why: the switches turned off, a zone laid over where
    /// one runs or one of its own in a zone, a host gone, or one that left its event behind. `askers` is everyone in the
    /// world.
    pub(crate) fn overdue(
        &mut self,
        askers: &[Asker],
        (rules, zones): (&Rules, &Zones),
        entities: &Registry,
        now: Instant,
    ) -> Vec<(u32, EndReason)> {
        self.running
            .iter_mut()
            .filter_map(|(id, running)| {
                let host = askers.iter().find(|asker| asker.id == running.host);
                let over = running.overdue(host, (rules, zones), now).or_else(|| {
                    of(entities, *id)
                        .any(|entity| zones.hold(entity.position()))
                        .then_some(EndReason::Zone)
                });
                Some((*id, over?))
            })
            .collect()
    }
}

impl Running {
    fn overdue(
        &mut self,
        host: Option<&Asker>,
        (rules, zones): (&Rules, &Zones),
        now: Instant,
    ) -> Option<EndReason> {
        let Some(host) = host.filter(|host| host.bucket == self.bucket) else {
            return Some(EndReason::HostLeft);
        };
        if !rules.on || !host.open || !host.kinds.allows(self.program.kind) {
            return Some(EndReason::Cancelled);
        }
        if zones.hold(self.at) {
            return Some(EndReason::Zone);
        }
        if lasts(&mut self.silent_since, !host.heard, now) >= HOST_SILENT {
            return Some(EndReason::HostLeft);
        }
        let far = distance(host.at, self.at) > ABANDONED_DISTANCE;
        (lasts(&mut self.far_since, far, now) >= ABANDONED_AFTER).then_some(EndReason::Cancelled)
    }
}

/// How long something has been so: `since` is kept while `so`, and forgotten when not.
fn lasts(since: &mut Option<Instant>, so: bool, now: Instant) -> Duration {
    if !so {
        *since = None;
        return Duration::ZERO;
    }
    now.saturating_duration_since(*since.get_or_insert(now))
}
