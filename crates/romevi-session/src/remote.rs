// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other players as a game shows them: each view's samples kept on the server's clock, and a
//! pose for any moment between two of them (interpolation, on a curve: `curve`).
//!
//! A game draws each other player some time behind the server's newest state, so there is nearly
//! always a sample on each side of the moment drawn and players move smoothly between updates.
//! That time is the player's own (`delay`): [`INTERPOLATION_DELAY`] for a player on a good line,
//! up to [`MAX_PLAYBACK_DELAY`] for one whose samples come late or seldom, measured from their
//! samples as they arrive. Only samples that changed are kept: a view repeats the newest sample
//! the server has, so a repeat says nothing new (and a late sender's repeats would draw them
//! stopping and then hurrying). A player who stood still and sets off is anchored where they
//! stood at the last view before. When updates stop a player is carried on at their last
//! velocity for at most [`MAX_EXTRAPOLATION`], then held still. The moment a player is drawn
//! at, in the server's milliseconds, is what a game names when it reports a shot at them
//! ([`Remotes::shown_at_of`]): the server judges the hit against where the target was then.
//!
//! Shared entities are drawn the same way, at [`INTERPOLATION_DELAY`]: their bodies on the same
//! clock, on the same curve, carried on at most [`MAX_EXTRAPOLATION`]. What is decided about them
//! (who simulates them, who sits where) is taken from the newest view at once, not delayed.

use std::collections::{BTreeMap, VecDeque};

use crate::entity::{Body, EntityId, Shared};
use crate::{PlayerId, Transform};

mod curve;
mod delay;
#[cfg(test)]
mod tests;

use curve::{body_at, pose_at};
use delay::Delay;
pub use delay::{DELAY_FALL, DELAY_RISE, LATENESS_MARGIN, MAX_PLAYBACK_DELAY};

/// The least time behind the newest state other players are drawn, in milliseconds: two
/// updates. Shared entities are drawn this far behind.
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

/// A speed below which, in metres a second, a sample is at rest: its repeats mean it stood.
const RESTING: f32 = 0.05;

struct Track {
    /// The samples that changed, on the server's clock.
    samples: VecDeque<(f64, Transform)>,
    /// The player's own delay.
    delay: Delay,
    /// The server's time of the newest view that listed them.
    heard: f64,
}

struct EntityTrack {
    /// The newest state, as the newest view has it.
    latest: Shared,
    /// The bodies that changed, on the server's clock.
    bodies: VecDeque<(f64, Body)>,
    /// The server's time of the newest view that had it.
    heard: f64,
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
                    insert_history(&mut track.samples, at, *pose);
                }
            }
            for entity in entities {
                if let Some(track) = self.entities.get_mut(&entity.id) {
                    insert_history(&mut track.bodies, at, entity.body);
                }
            }
            return;
        }
        self.newest = Some((time, at));
        let sample = at - local;
        let offset = match self.offset {
            Some(offset) if sample <= offset => (offset - DRIFT).max(sample),
            _ => sample,
        };
        self.offset = Some(offset);
        // How much later than the fastest this view came: what each changed sample in it waited.
        let late = local + offset - at;
        self.tracks.retain(|id, _| {
            players
                .iter()
                .any(|(seen, pose)| seen == id && pose.is_some())
        });
        for (id, pose) in players {
            if let Some(pose) = pose {
                let track = self.tracks.entry(*id).or_insert_with(|| Track {
                    samples: VecDeque::new(),
                    delay: Delay::default(),
                    heard: at,
                });
                let resting = |pose: &Transform| speed(pose.action().velocity) < RESTING;
                if add(&mut track.samples, (at, *pose), track.heard, resting) {
                    track.delay.arrived(at, late, pose.action().velocity, local);
                }
                track.heard = at;
            }
        }
        self.take_entities(at, entities);
    }

    /// The entities of the newest view, which the server made at `at`.
    fn take_entities(&mut self, at: f64, entities: &[Shared]) {
        self.entities
            .retain(|id, _| entities.iter().any(|entity| entity.id == *id));
        for entity in entities {
            let track = self
                .entities
                .entry(entity.id)
                .or_insert_with(|| EntityTrack {
                    latest: entity.clone(),
                    bodies: VecDeque::new(),
                    heard: at,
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
            let resting = |body: &Body| speed(body.velocity) < RESTING;
            add(&mut track.bodies, (at, entity.body), track.heard, resting);
            track.heard = at;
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

    /// The server's time, in its milliseconds (unwrapped), that this game draws shared entities
    /// at, and players on a good line ([`INTERPOLATION_DELAY`] behind).
    pub fn render_time(&self, local: f64) -> Option<f64> {
        Some(local + self.offset? - INTERPOLATION_DELAY)
    }

    /// The server's time this game draws player `id` at: their own delay behind.
    fn render_time_of(&self, track: &Track, local: f64) -> Option<f64> {
        Some(local + self.offset? - track.delay.at(local))
    }

    /// The server's clock at this game's `local` milliseconds, as the server counts them
    /// (wrapping): the newest view's time carried on at this game's pace, from the fastest
    /// arrival seen. Every game of a server reckons the same clock, each early by its own
    /// fastest one-way trip. None before the first view.
    pub fn server_now(&self, local: f64) -> Option<u32> {
        self.wrapped(local + self.offset?)
    }

    /// The moment this game shows shared entities at, as the server counts milliseconds: what a
    /// report of a blast or a shot at no player names.
    pub fn shown_at(&self, local: f64) -> Option<u32> {
        self.wrapped(self.render_time(local)?)
    }

    /// The moment this game shows player `id` at, as the server counts milliseconds: what a
    /// report of a shot at them names. None for a player not in range.
    pub fn shown_at_of(&self, id: PlayerId, local: f64) -> Option<u32> {
        self.wrapped(self.render_time_of(self.tracks.get(&id)?, local)?)
    }

    /// The server's time, in its milliseconds, of the sample whose actions player `id` is shown with
    /// now (the last one their drawing reached): dead or alive, they were so then. None for a player
    /// not in range.
    pub fn sampled_at_of(&self, id: PlayerId, local: f64) -> Option<u32> {
        let track = self.tracks.get(&id)?;
        let render = self.render_time_of(track, local)?;
        let reached = track.samples.partition_point(|(at, _)| *at <= render);
        let (at, _) = track.samples.get(reached.saturating_sub(1))?;
        self.wrapped(*at)
    }

    /// How far behind the newest state player `id` is drawn now, in milliseconds.
    pub fn delay_of(&self, id: PlayerId, local: f64) -> Option<f64> {
        Some(self.tracks.get(&id)?.delay.at(local))
    }

    /// An unwrapped server time as the server's wrapping milliseconds.
    fn wrapped(&self, render: f64) -> Option<u32> {
        let (raw, at) = self.newest?;
        Some(raw.wrapping_add((render - at).round() as i64 as i32 as u32))
    }

    /// The players to draw now, each where they were at their own render time.
    pub fn poses(&self, local: f64) -> Vec<(PlayerId, Transform)> {
        self.tracks
            .iter()
            .filter_map(|(id, track)| {
                let render = self.render_time_of(track, local)?;
                Some((*id, pose_at(&track.samples, render)?))
            })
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
    /// server's milliseconds: from the server's time of the newest view that listed them (a
    /// repeat of a sample counts as hearing it again) to the server's time now as this game
    /// reckons it.
    pub fn age(&self, id: PlayerId, local: f64) -> Option<f64> {
        Some(local + self.offset? - self.tracks.get(&id)?.heard)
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

/// Speed in metres a second.
fn speed(velocity: [f32; 3]) -> f32 {
    (velocity[0] * velocity[0] + velocity[1] * velocity[1] + velocity[2] * velocity[2]).sqrt()
}

/// Add the newest view's `sample` (its server time and value): only when it changed, and
/// whether it did. A value at rest that repeated until `heard` (the view before this one) stood
/// there until then: it is put there again at `heard`, so the move starts then and is not
/// blended over the whole time it stood.
fn add<T: Copy + PartialEq>(
    samples: &mut VecDeque<(f64, T)>,
    (at, value): (f64, T),
    heard: f64,
    resting: impl Fn(&T) -> bool,
) -> bool {
    if let Some(&(last_at, last)) = samples.back() {
        if last == value {
            return false;
        }
        if resting(&last) && heard > last_at && heard < at {
            insert(samples, heard, last);
        }
    }
    insert(samples, at, value);
    true
}

/// Add a late view's sample at `at` to the history, unless the sample before it is the same.
fn insert_history<T: Copy + PartialEq>(samples: &mut VecDeque<(f64, T)>, at: f64, value: T) {
    let index = samples.partition_point(|(time, _)| *time < at);
    if index > 0 && samples[index - 1].1 == value {
        return;
    }
    insert(samples, at, value);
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
