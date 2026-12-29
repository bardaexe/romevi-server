// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Players' state on the datagram lane: a game's syncs, the server's views, and the deltas
//! both build on.

use std::time::Duration;

use crate::datagram::SPACING;
use crate::{Error, PlayerId, Transform, entity, motion, state};

/// One view from the server, read: when it was made (the server's milliseconds), the roster's
/// revision, the world, every player in range with their state, and every shared entity the
/// game knows of now.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub time: u32,
    pub revision: u64,
    pub world_epoch: u64,
    pub players: Vec<(PlayerId, Option<Transform>)>,
    pub entities: Vec<entity::Shared>,
}

/// What the server has of the entities a game reported once it confirmed a sync: each one's
/// generation and body.
type Reported = std::collections::BTreeMap<entity::EntityId, (u32, entity::PackedBody)>;

/// Every so often a game says how an entity it simulates is even when it did not change: a server
/// that hears nothing of it takes it for a game that hangs.
const SAID_AGAIN: Duration = Duration::from_millis(500);
/// A game that simulates more than this says a slow entity only as often as at the pace of
/// [`SPACING`]: that leaves its line to what is fast.
const FEW: usize = 8;
/// An entity this fast, in centimetres a second, is said in every sync.
const FAST: i64 = 500;

/// What a connection keeps to send and read deltas: its own samples and reports by number, and
/// what it knew after each view it decoded.
pub struct Deltas {
    sent: state::Baselines<Option<state::Packed>>,
    reported: state::Baselines<Reported>,
    /// The sync each entity this game simulates was last said in.
    said: std::collections::BTreeMap<entity::EntityId, u32>,
    /// The last sample of ours the server decoded.
    acked: u32,
    views: state::Baselines<state::Seen>,
    /// The newest view decoded.
    newest: u32,
    /// [`SAID_AGAIN`] in syncs, at the pace they go.
    said_again: u32,
    /// [`SPACING`] in syncs.
    slow_every: u32,
    /// How many syncs back the server has this game's sample.
    reach: u32,
}

/// Whether `body` goes at [`FAST`] or faster.
fn fast(body: &entity::PackedBody) -> bool {
    let squared: i64 = body.velocity.iter().map(|v| i64::from(*v).pow(2)).sum();
    squared >= FAST * FAST
}

impl Default for Deltas {
    fn default() -> Self {
        let mut deltas = Self {
            sent: state::Baselines::default(),
            reported: state::Baselines::default(),
            said: std::collections::BTreeMap::new(),
            acked: 0,
            views: state::Baselines::default(),
            newest: 0,
            said_again: 0,
            slow_every: 1,
            reach: state::BASELINES_OF_ALL,
        };
        deltas.every(SPACING);
        deltas
    }
}

impl Deltas {
    /// Syncs go every `spacing` from now on.
    pub fn every(&mut self, spacing: Duration) {
        let syncs = SAID_AGAIN.as_millis() / spacing.as_millis().max(1);
        self.said_again = u32::try_from(syncs).unwrap_or(u32::MAX);
        let slow = SPACING.as_millis() / spacing.as_millis().max(1);
        self.slow_every = u32::try_from(slow).unwrap_or(u32::MAX).max(1);
        // A server that takes more keeps more.
        self.reach = if spacing < SPACING {
            state::BASELINES as u32
        } else {
            state::BASELINES_OF_ALL
        };
    }

    /// The bytes of a sync: the sample against the last one the server decoded, when it is
    /// still kept, and the reports of the entities `simulated` that changed since then or were
    /// not said for a while ([`SAID_AGAIN`]).
    pub fn sync(
        &mut self,
        epoch: u64,
        sequence: u32,
        pose: Option<Transform>,
        simulated: &[entity::Report],
    ) -> Vec<u8> {
        let sample = pose.map(state::Packed::pack);
        self.sent.keep(sequence, sample);
        let base = self
            .sent
            .get(self.acked)
            .filter(|_| self.acked != 0 && self.acked != sequence)
            .filter(|_| sequence.wrapping_sub(self.acked) <= self.reach)
            .flatten();
        let confirmed = (self.acked != 0)
            .then(|| self.reported.get(self.acked))
            .flatten()
            .unwrap_or_default();
        // What changed and what was not said for a while; what was said longest ago first, so that
        // of more than one sync carries none is left out for long.
        let said = |report: &entity::Report| self.said.get(&report.id).copied();
        let mut reports: Vec<entity::Report> = simulated
            .iter()
            .filter(|report| {
                // One said lately that is slow waits for its sync.
                if simulated.len() > FEW
                    && !sequence.is_multiple_of(self.slow_every)
                    && said(report)
                        .is_some_and(|before| sequence.wrapping_sub(before) < self.slow_every)
                    && !fast(&report.body)
                {
                    return false;
                }
                confirmed.get(&report.id) != Some(&(report.generation, report.body))
                    || said(report)
                        .is_none_or(|before| sequence.wrapping_sub(before) >= self.said_again)
            })
            .copied()
            .collect();
        reports.sort_by_key(|report| {
            std::cmp::Reverse(said(report).map_or(u32::MAX, |before| sequence.wrapping_sub(before)))
        });
        reports.truncate(state::MAX_REPORTS);
        self.said = simulated
            .iter()
            .filter_map(|report| Some((report.id, *self.said.get(&report.id)?)))
            .chain(reports.iter().map(|report| (report.id, sequence)))
            .collect();
        // What the server has once it confirms this sync: what it had, and these.
        let mut after: Reported = simulated
            .iter()
            .filter_map(|report| Some((report.id, *confirmed.get(&report.id)?)))
            .collect();
        for report in &reports {
            after.insert(report.id, (report.generation, report.body));
        }
        self.reported.keep(sequence, after);
        state::Sync {
            epoch,
            sequence,
            ack: self.newest,
            base: self.acked,
            sample,
            reports,
        }
        .encode(base.as_ref())
    }

    /// Read a view's bytes. An older view than the newest is still read (its samples are history).
    /// A view that cannot be read changes nothing.
    pub fn view(&mut self, bytes: &[u8]) -> Result<Update, Error> {
        let view = state::View::decode(bytes, |number| self.views.get(number))?;
        let before = (view.base != 0)
            .then(|| self.views.get(view.base))
            .flatten();
        let seen = view.seen(before.as_ref());
        let entities = seen
            .entities
            .iter()
            .map(|(id, packed)| entity::Shared::read(*id, packed))
            .collect::<Result<Vec<_>, Error>>()?;
        let players = view
            .players
            .iter()
            .map(|(id, sample)| {
                Ok((
                    *id,
                    match sample {
                        Some(sample) => Some(sample.unpack()?),
                        None => None,
                    },
                ))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        self.views.keep(view.number, seen);
        if motion::newer(view.number, self.newest) || self.newest == 0 {
            self.newest = view.number;
        }
        if view.ack != 0 && (self.acked == 0 || motion::newer(view.ack, self.acked)) {
            self.acked = view.ack;
        }
        Ok(Update {
            time: view.time,
            revision: view.revision,
            world_epoch: view.epoch,
            players,
            entities,
        })
    }

    /// Read the datagrams of views that came, oldest first. One that cannot be read (its
    /// baseline is gone, or it carries what this side refuses) is left out and adds one to
    /// `unread`.
    pub fn read_all(&mut self, datagrams: Vec<Vec<u8>>, unread: &mut u64) -> Vec<Update> {
        let mut updates = Vec::with_capacity(datagrams.len());
        for bytes in datagrams {
            match self.view(&bytes) {
                Ok(update) => updates.push(update),
                Err(_) => *unread = unread.saturating_add(1),
            }
        }
        updates
    }

    /// The seat was taken back: the server kept none of this.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_that_cannot_be_read_are_counted_and_change_nothing() {
        let mut deltas = Deltas::default();
        let mut unread = 0u64;
        let first = state::View {
            number: 4,
            time: 500,
            base: 0,
            ack: 0,
            revision: 2,
            epoch: 1,
            players: Vec::new(),
            entities: Vec::new(),
        };
        let read = deltas.read_all(vec![first.encode(None)], &mut unread);
        assert_eq!(read.len(), 1);
        assert_eq!(unread, 0);
        assert_eq!((deltas.newest, deltas.acked), (4, 0));
        // Garbage, nothing at all, and a delta on a view this side never had.
        let orphan = state::View {
            number: 6,
            base: 5,
            ..first.clone()
        };
        let known = state::Seen::default();
        let junk = vec![vec![0xA5; 9], Vec::new(), orphan.encode(Some(&known))];
        assert!(deltas.read_all(junk, &mut unread).is_empty());
        assert_eq!(unread, 3);
        assert_eq!((deltas.newest, deltas.acked), (4, 0));
        assert!(deltas.views.get(6).is_none());
        // The kept view is still a baseline: a delta on it reads, and adds nothing to the count.
        let next = state::View {
            number: 7,
            base: 4,
            ..first.clone()
        };
        let base = deltas.views.get(4);
        let read = deltas.read_all(vec![next.encode(base.as_ref())], &mut unread);
        assert_eq!(read.len(), 1);
        assert_eq!(unread, 3);
        assert_eq!(deltas.newest, 7);
    }
    #[test]
    fn what_does_not_change_is_still_said_every_half_second() {
        let report = |n: u64| entity::Report {
            id: entity::EntityId::new(u64::from(entity::ENTITY_BASE) + n).unwrap(),
            generation: 1,
            body: entity::PackedBody::pack(&entity::Body::at([0.0; 3], 0.0)).unwrap(),
        };
        // Forty that move all the time, more than a sync carries, and ten that stand still.
        let moving = 40;
        let still_ones: Vec<entity::Report> = (0..50).map(report).collect();
        let mut deltas = Deltas::default();
        let again = deltas.said_again;
        let mut said = std::collections::BTreeMap::new();
        for sequence in 1..=100u32 {
            let mut simulated = still_ones.clone();
            for report in &mut simulated[..moving] {
                report.body.velocity[0] = sequence as i16;
            }
            let bytes = deltas.sync(1, sequence, None, &simulated);
            let sync = state::Sync::decode(&bytes, |_| None).unwrap();
            // The server confirms each.
            deltas.acked = sequence;
            assert!(sync.reports.len() <= state::MAX_REPORTS);
            for report in &sync.reports {
                if let Some(before) = said.insert(report.id, sequence) {
                    let since = sequence - before;
                    assert!(since <= again + 2, "{:?}: {since}", report.id);
                }
            }
        }
        assert_eq!(said.len(), still_ones.len());
        assert!(said.values().all(|last| *last >= 100 - again - 2));
    }

    #[test]
    fn a_sample_is_told_against_one_the_server_still_has() {
        let pose = Transform::new([1.0, 2.0, 3.0], 0.0).ok();
        // The last number told against number 1: this end has 64 with the one it sends.
        for (spacing, last) in [(SPACING, 33), (SPACING / 2, 64)] {
            let mut deltas = Deltas::default();
            deltas.every(spacing);
            deltas.sync(1, 1, pose, &[]);
            deltas.acked = 1;
            let mut bytes = |sequence| deltas.sync(1, sequence, pose, &[]);
            let sizes: Vec<usize> = (2..=70).map(|n| bytes(n).len()).collect();
            let small = sizes.iter().take_while(|size| **size <= sizes[0]).count();
            assert_eq!(small + 1, last, "{spacing:?}");
        }
    }

    #[test]
    fn at_a_faster_pace_only_what_is_fast_is_in_every_sync() {
        let report = |n: u64, speed: f32| entity::Report {
            id: entity::EntityId::new(u64::from(entity::ENTITY_BASE) + n).unwrap(),
            generation: 1,
            body: entity::PackedBody::pack(&entity::Body {
                velocity: [speed, 0.0, 0.0],
                ..entity::Body::at([0.0; 3], 0.0)
            })
            .unwrap(),
        };
        let mut deltas = Deltas::default();
        deltas.every(Duration::from_millis(25));
        let (mut walks, mut drives) = (0, 0);
        for sequence in 1..=40u32 {
            // Both change with every sync.
            let step = sequence as f32 / 100.0;
            let mut simulated = vec![report(1, 1.5 + step), report(2, 20.0 + step)];
            // Enough others that stand.
            simulated.extend((3..12).map(|n| report(n, 0.0)));
            let bytes = deltas.sync(1, sequence, None, &simulated);
            let sync = state::Sync::decode(&bytes, |_| None).unwrap();
            deltas.acked = sequence;
            for report in &sync.reports {
                if report.id == simulated[0].id {
                    walks += 1;
                } else if report.id == simulated[1].id {
                    drives += 1;
                }
            }
        }
        assert_eq!(drives, 40);
        assert!((20..=21).contains(&walks), "{walks}");
    }
}
