// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other players as a game shows them: each view's samples kept on the server's clock, and a
//! pose for any moment between two of them (interpolation).
//!
//! A game draws other players [`INTERPOLATION_DELAY`] behind the server's newest state, so there
//! is nearly always a sample on each side of the moment drawn and players move smoothly between
//! updates. When updates stop it carries a player on at their last velocity for at most
//! [`MAX_EXTRAPOLATION`], then holds them still. The moment drawn, in the server's milliseconds,
//! is also what a game names when it reports a shot ([`Remotes::shown_at`]): the server judges
//! the hit against where the target was then.
//!
//! Shared entities are drawn the same way: their bodies on the same clock, interpolated and
//! carried on at most [`MAX_EXTRAPOLATION`]. What is decided about them (who simulates them,
//! who sits where) is taken from the newest view at once, not delayed.

use std::collections::{BTreeMap, VecDeque};

use crate::entity::{Body, EntityId, Shared};
use crate::{PlayerId, Transform};

mod curve;
#[cfg(test)]
mod tests;

use curve::{body_at, pose_at};

/// How far behind the newest state other players are drawn, in milliseconds: two updates.
pub const INTERPOLATION_DELAY: f64 = 100.0;
/// How long a player is carried on at their last velocity when updates stop.
pub const MAX_EXTRAPOLATION: f64 = 250.0;
/// Samples kept for each player: a second at 20 a second.
const KEPT: usize = 20;
/// How fast the clock estimate lets the network grow slower, in milliseconds a view.
const DRIFT: f64 = 0.05;
/// Metres a vehicle moves at most between two views: farther is a jump, not a drive.
const JUMP: f32 = 25.0;
/// Milliseconds a second: the clocks here count milliseconds.
const MS_PER_SECOND: f64 = 1000.0;

struct Track {
    samples: VecDeque<(f64, Transform)>,
}

struct EntityTrack {
    /// The newest state, as the newest view has it.
    latest: Shared,
    bodies: VecDeque<(f64, Body)>,
}

/// The players in range, with their recent samples, and the server's clock as this game sees it.
#[derive(Default)]
pub struct Remotes {
    tracks: BTreeMap<PlayerId, Track>,
    entities: BTreeMap<EntityId, EntityTrack>,
    /// The server's milliseconds minus this game's: the earliest arrival seen.
    offset: Option<f64>,
    /// The newest server time, unwrapped.
    newest: Option<(u32, f64)>,
}

impl Remotes {
    /// One view from the server: its clock (`time`, the server's milliseconds), every player
    /// in range and every entity the game knows of. `local` is this game's milliseconds when it
    /// arrived. A player the view does not list, or lists without a pose, is gone; so is an
    /// entity it does not have.
    pub fn receive(
        &mut self,
        time: u32,
        local: f64,
        players: &[(PlayerId, Option<Transform>)],
        entities: &[Shared],
    ) {
        let at = self.unwrap(time);
        if self.newest.is_some_and(|(_, newest)| at < newest) {
            // An older view arriving late: its samples are history; the list of who is in
            // range is the newer view's.
            for (id, pose) in players {
                if let (Some(track), Some(pose)) = (self.tracks.get_mut(id), pose) {
                    insert(&mut track.samples, at, *pose);
                }
            }
            for entity in entities {
                if let Some(track) = self.entities.get_mut(&entity.id) {
                    insert(&mut track.bodies, at, entity.body);
                }
            }
            return;
        }
        self.newest = Some((time, at));
        let sample = at - local;
        self.offset = Some(match self.offset {
            Some(offset) if sample <= offset => (offset - DRIFT).max(sample),
            _ => sample,
        });
        self.tracks.retain(|id, _| {
            players
                .iter()
                .any(|(seen, pose)| seen == id && pose.is_some())
        });
        for (id, pose) in players {
            if let Some(pose) = pose {
                let track = self.tracks.entry(*id).or_insert_with(|| Track {
                    samples: VecDeque::new(),
                });
                insert(&mut track.samples, at, *pose);
            }
        }
        self.entities
            .retain(|id, _| entities.iter().any(|entity| entity.id == *id));
        for entity in entities {
            let track = self
                .entities
                .entry(entity.id)
                .or_insert_with(|| EntityTrack {
                    latest: entity.clone(),
                    bodies: VecDeque::new(),
                });
            // A new generation may put it somewhere else at once (a teleport, a new simulator
            // starting from the server's state): its history is not blended into that.
            if track.latest.generation != entity.generation
                && track
                    .bodies
                    .back()
                    .is_some_and(|(_, body)| far(body.position, entity.body.position))
            {
                track.bodies.clear();
            }
            track.latest = entity.clone();
            insert(&mut track.bodies, at, entity.body);
        }
    }

    /// The entities this game knows of, each where it is drawn now; what is decided about them
    /// (simulator, seats) as the newest view has it.
    pub fn entities(&self, local: f64) -> Vec<Shared> {
        let render = self.render_time(local);
        self.entities
            .values()
            .map(|track| {
                let body = render
                    .and_then(|render| body_at(&track.bodies, render))
                    .unwrap_or(track.latest.body);
                Shared {
                    body,
                    ..track.latest.clone()
                }
            })
            .collect()
    }

    /// The newest state of entity `id`, not interpolated.
    pub fn entity(&self, id: EntityId) -> Option<&Shared> {
        self.entities.get(&id).map(|track| &track.latest)
    }

    /// Forget everyone: the session ended or the seat was taken back.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The server's time, in its milliseconds (unwrapped), that this game draws other players at.
    pub fn render_time(&self, local: f64) -> Option<f64> {
        Some(local + self.offset? - INTERPOLATION_DELAY)
    }

    /// The moment this game shows other players at, as the server counts milliseconds: what a
    /// shot report names.
    pub fn shown_at(&self, local: f64) -> Option<u32> {
        let (raw, at) = self.newest?;
        let render = self.render_time(local)?;
        Some(raw.wrapping_add((render - at).round() as i64 as i32 as u32))
    }

    /// The players to draw now, each where they were at [`Remotes::render_time`].
    pub fn poses(&self, local: f64) -> Vec<(PlayerId, Transform)> {
        let Some(render) = self.render_time(local) else {
            return Vec::new();
        };
        self.tracks
            .iter()
            .filter_map(|(id, track)| Some((*id, pose_at(&track.samples, render)?)))
            .collect()
    }

    /// Who is in range now.
    pub fn players(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.tracks.keys().copied()
    }

    /// The newest sample of `id`.
    pub fn latest(&self, id: PlayerId) -> Option<Transform> {
        self.tracks.get(&id)?.samples.back().map(|(_, pose)| *pose)
    }

    /// How old the newest sample of `id` is at this game's `local` milliseconds, in the
    /// server's milliseconds: from the server's time of the view that carried it to the
    /// server's time now as this game reckons it.
    pub fn age(&self, id: PlayerId, local: f64) -> Option<f64> {
        let (at, _) = self.tracks.get(&id)?.samples.back()?;
        Some(local + self.offset? - at)
    }

    fn unwrap(&self, time: u32) -> f64 {
        match self.newest {
            None => f64::from(time),
            Some((raw, at)) => at + f64::from(time.wrapping_sub(raw) as i32),
        }
    }
}

/// Farther apart than a vehicle moves between two views.
fn far(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>() > JUMP * JUMP
}

fn insert<T>(samples: &mut VecDeque<(f64, T)>, at: f64, pose: T) {
    let index = samples.partition_point(|(time, _)| *time < at);
    if samples.get(index).is_some_and(|(time, _)| *time == at) {
        samples[index].1 = pose;
    } else {
        samples.insert(index, (at, pose));
    }
    while samples.len() > KEPT {
        samples.pop_front();
    }
}
