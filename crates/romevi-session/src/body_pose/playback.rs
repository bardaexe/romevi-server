// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other players' poses as a game shows them: each player's last few, kept by when their game read
//! them, and shown at the delay that player's movement is drawn at (`crate::remote`), so the body
//! moves with the place it is drawn at. Between two poses the stand-in goes from one to the next
//! ([`Shown::fraction`]). A player whose poses stopped coming shows none once the newest is older
//! than [`STALE_MS`] past their delay: the stand-in animates itself again.
//!
//! Times are this game's milliseconds (the clock the movement runs on), passed in. A pose says
//! when its game read it, on that game's clock; the quickest pose to come says how the two clocks
//! stand to each other, so a pose that came late is still shown in its place and an unsteady
//! line does not make a standing body jerk.

use std::collections::{BTreeMap, VecDeque};

use super::BodyPose;
use crate::PlayerId;

/// How long past a player's delay their newest pose is still shown, in milliseconds.
pub const STALE_MS: f64 = 500.0;
/// How many poses of a player are kept.
pub const MAX_KEPT: usize = 8;

/// What to show of a player now: from one pose to the next, this far between them (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown<'a> {
    pub from: &'a BodyPose,
    pub to: &'a BodyPose,
    pub fraction: f32,
}

/// How fast the reckoned way between two clocks lets the line grow slower, in milliseconds a
/// pose.
const DRIFT: f64 = 0.05;
/// A pose this far (milliseconds) from where the clocks were reckoned to stand is from a game
/// that began anew.
const NEW_CLOCK: f64 = 5000.0;

/// One pose and when it was read, on this game's clock.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    at: f64,
    pose: BodyPose,
}

/// One player's poses.
#[derive(Debug)]
struct Poses {
    kept: VecDeque<Kept>,
    /// The newest reading's own time, and that time on this game's clock (never wrapping).
    newest: (u32, f64),
    /// When the last one came.
    came: f64,
}

/// The poses of the players near this one.
#[derive(Debug, Default)]
pub struct Playback {
    players: BTreeMap<PlayerId, Poses>,
}

impl Playback {
    /// Player `player`'s `pose`, which came at `local`.
    pub fn receive(&mut self, player: PlayerId, pose: BodyPose, local: f64) {
        let poses = self.players.entry(player).or_insert_with(|| Poses {
            kept: VecDeque::new(),
            newest: (pose.sampled, local),
            came: local,
        });
        let since = pose.sampled.wrapping_sub(poses.newest.0) as i32;
        // Read this long after the newest: due then, and no later than it came.
        let due = poses.newest.1 + f64::from(since);
        let at = if (local - due).abs() > NEW_CLOCK || local < poses.came {
            poses.kept.clear();
            local
        } else {
            (due + DRIFT).min(local)
        };
        if since > 0 || poses.kept.is_empty() {
            poses.newest = (pose.sampled, at);
        }
        poses.came = local;
        let index = poses.kept.partition_point(|kept| kept.at < at);
        poses.kept.insert(index, Kept { at, pose });
        while poses.kept.len() > MAX_KEPT {
            poses.kept.pop_front();
        }
    }

    /// What to show of `player` at `local`, drawn `delay` milliseconds behind: none when no pose
    /// of theirs is fresh enough.
    pub fn shown(&self, player: PlayerId, local: f64, delay: f64) -> Option<Shown<'_>> {
        let kept = &self.players.get(&player)?.kept;
        let newest = kept.back()?;
        let render = local - delay.max(0.0);
        if render - newest.at > STALE_MS {
            return None;
        }
        let before = kept.iter().rposition(|pose| pose.at <= render);
        let (from, to) = match before {
            None => (kept.front()?, kept.front()?),
            Some(index) => (&kept[index], kept.get(index + 1).unwrap_or(&kept[index])),
        };
        let span = to.at - from.at;
        let fraction = if span > 0.0 {
            ((render - from.at) / span).clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        // A body of another rig is not gone through: the new one is shown as it is.
        let from = if from.pose.rig == to.pose.rig {
            from
        } else {
            to
        };
        Some(Shown {
            from: &from.pose,
            to: &to.pose,
            fraction,
        })
    }

    /// The players whose newest pose is older than twice [`STALE_MS`] at `local` are forgotten.
    pub fn prune(&mut self, local: f64) {
        self.players.retain(|_, poses| {
            poses
                .kept
                .back()
                .is_some_and(|newest| local - newest.at <= 2.0 * STALE_MS)
        });
    }

    /// The players with poses kept.
    pub fn players(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.players.keys().copied()
    }

    /// Everything forgotten.
    pub fn clear(&mut self) {
        self.players.clear();
    }
}
