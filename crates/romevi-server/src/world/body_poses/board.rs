// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The newest body pose of each player, and what each game was passed of them.
//!
//! A game sends its player's pose as often as it likes; the server keeps one a player at most
//! every [`MIN_GAP`] and only a newer one (by the number its game gave it), checked before it is
//! kept. Each of a game's views is a look, and every [`ROUND`] of them begins a round: the players whose tier is due ([`super::tiers`]) and
//! whose newest pose that game was not passed yet are passed on, nearest first, up to
//! [`ROUND_BUDGET`] bytes. A pose older than [`STALE`] is not passed on: that player's game
//! stopped sending (it left, or the owner turned the poses off), and their stand-ins animate
//! themselves again. Nothing here waits: the clock is passed in.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::body_pose::{BodyPose, MAX_BODY_POSE};
use romevi_session::datagram::{Pace, SPACING, TAKEN_EARLY};

use super::tiers;

/// The least time between two poses of a player that are kept.
pub(crate) const MIN_GAP: Duration = Duration::from_millis(30);
/// A pose older than this is not passed on.
pub(crate) const STALE: Duration = Duration::from_millis(500);
/// A player who sent no pose and synced no view for this long is forgotten.
pub(crate) const FORGET_AFTER: Duration = Duration::from_secs(10);
/// A player's game that stopped sending for this long may start its count again.
pub(crate) const RESTART_AFTER: Duration = Duration::from_secs(1);
/// How often the players heard from no more are looked for.
pub(crate) const PRUNE_EVERY: Duration = Duration::from_secs(1);
/// The time of a round: looks closer together are of one, whatever the pace of the syncs.
pub(crate) const ROUND: Duration = SPACING;
/// The most bytes of poses one round passes on: a dozen of the largest.
pub(crate) const ROUND_BUDGET: usize = 12 * MAX_BODY_POSE;

/// A player's newest pose.
#[derive(Clone, Debug)]
struct Latest {
    sequence: u32,
    at: Instant,
    bytes: Arc<[u8]>,
}

/// What one game was passed.
#[derive(Debug, Default)]
struct Watcher {
    round: u64,
    /// When the next round begins.
    rounds: Option<Pace>,
    seen: Option<Instant>,
    /// Each player's pose number last passed to this game.
    passed: BTreeMap<PlayerId, u32>,
}

/// One pose to pass on: whose, its number and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Passed {
    pub(crate) sender: PlayerId,
    pub(crate) sequence: u32,
    pub(crate) bytes: Arc<[u8]>,
}

/// Why a pose was not kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Sooner than [`MIN_GAP`] after the last one kept.
    TooSoon,
    /// Not newer than the last one kept.
    Old,
    /// Not a pose.
    Malformed,
}

/// The players' newest poses and what each game was passed.
#[derive(Debug, Default)]
pub(crate) struct Board {
    latest: BTreeMap<PlayerId, Latest>,
    watchers: BTreeMap<PlayerId, Watcher>,
    /// When the players heard from no more were last looked for.
    pruned: Option<Instant>,
}

impl Board {
    /// Player `sender`'s pose `bytes`, numbered `sequence` by their game, which came at `now`,
    /// kept as it came, with the clips it carries.
    pub(crate) fn arrived(
        &mut self,
        sender: PlayerId,
        sequence: u32,
        bytes: &[u8],
        now: Instant,
    ) -> Result<(), Refused> {
        if let Some(last) = self.latest.get(&sender) {
            let since = now.saturating_duration_since(last.at);
            if since < MIN_GAP {
                return Err(Refused::TooSoon);
            }
            if sequence <= last.sequence && since <= RESTART_AFTER {
                return Err(Refused::Old);
            }
        }
        let kept = kept(bytes).ok_or(Refused::Malformed)?;
        self.latest.insert(
            sender,
            Latest {
                sequence,
                at: now,
                bytes: kept,
            },
        );
        Ok(())
    }

    /// Game `viewer`'s round at `now`, with the other players it is shown (each with how far
    /// they are, in metres): the poses to pass it, nearest first.
    pub(crate) fn round(
        &mut self,
        viewer: PlayerId,
        others: &[(PlayerId, f32)],
        now: Instant,
    ) -> Vec<Passed> {
        if self
            .pruned
            .is_none_or(|pruned| now.saturating_duration_since(pruned) >= PRUNE_EVERY)
        {
            self.prune(now);
        }
        let watcher = self.watchers.entry(viewer).or_default();
        let rounds = watcher.rounds.get_or_insert_with(|| Pace::new(now));
        if rounds.allows(now, TAKEN_EARLY) {
            rounds.went(now, ROUND);
            watcher.round = watcher.round.wrapping_add(1);
        }
        watcher.seen = Some(now);
        let mut budget = ROUND_BUDGET;
        let mut passed = Vec::new();
        for sender in tiers::due(watcher.round, others) {
            let Some(latest) = self.latest.get(&sender) else {
                continue;
            };
            let fresh = now.saturating_duration_since(latest.at) <= STALE;
            let new = watcher.passed.get(&sender) != Some(&latest.sequence);
            if !fresh || !new || latest.bytes.len() > budget {
                continue;
            }
            budget -= latest.bytes.len();
            watcher.passed.insert(sender, latest.sequence);
            passed.push(Passed {
                sender,
                sequence: latest.sequence,
                bytes: Arc::clone(&latest.bytes),
            });
        }
        passed
    }

    /// Everything of the players not heard from for [`FORGET_AFTER`] at `now` is forgotten.
    pub(crate) fn prune(&mut self, now: Instant) {
        self.pruned = Some(now);
        let live = |at: Instant| now.saturating_duration_since(at) <= FORGET_AFTER;
        self.latest.retain(|_, latest| live(latest.at));
        self.watchers
            .retain(|_, watcher| watcher.seen.is_some_and(live));
        let latest = &self.latest;
        for watcher in self.watchers.values_mut() {
            watcher
                .passed
                .retain(|sender, _| latest.contains_key(sender));
        }
    }

    /// How many players' poses are kept.
    #[cfg(test)]
    pub(crate) fn players(&self) -> usize {
        self.latest.len()
    }
}

/// The bytes kept of a pose that came: the same; none when it is not a pose.
fn kept(bytes: &[u8]) -> Option<Arc<[u8]>> {
    if bytes.len() > MAX_BODY_POSE {
        return None;
    }
    BodyPose::decode(bytes).ok()?;
    Some(Arc::from(bytes))
}
