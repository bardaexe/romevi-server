// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Other players as a game shows them: each view's samples kept on the server's clock, and a
//! pose for any moment between two of them (interpolation, on a curve: `curve`).
//!
//! A game draws each other player some time behind the server's newest state, so there is nearly
//! always a sample on each side of the moment drawn and players move smoothly between updates.
//! That time is the player's own (`delay`): [`LEAST_PLAYBACK_DELAY`] for a player on a good line,
//! up to [`MAX_PLAYBACK_DELAY`] for one whose samples come late or seldom, measured from their
//! samples as they arrive. Only samples that changed are kept: a view repeats the newest sample
//! the server has, so a repeat says nothing new (and a late sender's repeats would draw them
//! stopping and then hurrying). A player who stood still and sets off is anchored where they
//! stood at the last view before. When updates stop a player is carried on along their last
//! velocity, slowing, for at most [`MAX_EXTRAPOLATION`], then held still. When a sample shows
//! they went elsewhere, what is drawn goes over to it (`catch_up`) and does not jump; only a
//! teleport does, on foot or with the vehicle. The moment a player is drawn
//! at, in the server's milliseconds, is what a game names when it reports a shot at them
//! ([`Remotes::shown_at_of`]): the server judges the hit against where the target was then.
//!
//! Shared entities are drawn the same way, at [`INTERPOLATION_DELAY`]: their bodies on the same
//! clock, on the same curve, carried on at most [`MAX_EXTRAPOLATION`]. What is decided about them
//! (who simulates them, who sits where) is taken from the newest view at once, not delayed.

use std::collections::{BTreeMap, VecDeque};

use crate::entity::{Body, EntityId, Shared};
use crate::{PlayerId, Transform};

mod catch_up;
mod curve;
mod delay;
mod rotation;
mod shared_clock;
#[cfg(test)]
mod tests;
mod timing;

use catch_up::{CatchUp, teleported};
use curve::{body_at, pose_at};
use delay::Delay;
pub use delay::{
    Arrivals, DELAY_FALL, DELAY_RISE, LATENESS_MARGIN, LEAST_PLAYBACK_DELAY, MAX_PLAYBACK_DELAY,
};
pub use shared_clock::{STAND_STILL_MOST, SharedClock, TRIPS_KEPT};

/// How far behind the newest state shared entities are drawn, in milliseconds: two updates.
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
/// Something just given to this game is taken for moved by a script when it is farther from where it was
/// drawn than this many times the way it goes at its speed...
const GAP_OF_SPEED: f32 = 1.5;
/// ...and this much, in metres.
const GAP_AT_REST: f32 = 0.25;
/// Milliseconds in a second.
const MILLISECONDS: f64 = 1000.0;

struct Track {
    /// The samples that changed, on the server's clock.
    samples: VecDeque<(f64, Transform)>,
    /// The player's own delay.
    delay: Delay,
    /// What is drawn going over to where a late sample says they are.
    catch_up: CatchUp,
    /// The server's time of the newest view that listed them.
    heard: f64,
}

impl Track {
    /// Where the player is drawn at this game's `local` milliseconds, with the server's clock
    /// `offset` ahead.
    fn drawn(&self, local: f64, offset: f64) -> Option<Transform> {
        let render = local + offset - self.delay.at(local);
        Some(self.catch_up.on(pose_at(&self.samples, render)?, local))
    }

    /// The newest view's `pose`, made at `at`, which came `late` milliseconds later than the
    /// fastest would. `offsets` are the server's clock over this game's before this view and with
    /// it: what is drawn changes with either, and goes over to the new place.
    fn take(&mut self, (at, pose): (f64, Transform), late: f64, local: f64, offsets: (f64, f64)) {
        let before = self.drawn(local, offsets.0);
        let last = self.samples.back().copied();
        if last.is_some_and(|last| teleported(last, (at, pose))) {
            self.samples.clear();
            self.catch_up = CatchUp::default();
            self.samples.push_back((at, pose));
        } else {
            let resting = |pose: &Transform| speed(pose.action().velocity) < RESTING;
            let when = last.map_or(at, |(taken, last)| timed((taken, last), (at, pose)));
            if add(&mut self.samples, (when, pose), self.heard, resting) {
                let waited = at + late - when;
                self.delay
                    .arrived(when, waited, pose.action().velocity, local);
            }
            self.catch_up = CatchUp::default();
            if let Some((before, after)) = before.zip(self.drawn(local, offsets.1)) {
                self.catch_up = CatchUp::from(&before, &after, local);
            }
        }
        self.heard = at;
    }
}

/// When `next`, stamped `at`, was taken, after the sample `last` taken at `taken` ([`timing`]).
fn timed((taken, last): (f64, Transform), (at, next): (f64, Transform)) -> f64 {
    let (from, to) = (last.position(), next.position());
    let went = speed(std::array::from_fn(|k| to[k] - from[k]));
    let speeds = [last, next].map(|pose| speed(pose.action().velocity));
    timing::taken(at, taken, went, speeds)
}

struct EntityTrack {
    /// The newest state, as the newest view has it.
    latest: Shared,
    /// The bodies that changed, on the server's clock.
    bodies: VecDeque<(f64, Body)>,
    /// The server's time of the newest view that had it.
    heard: f64,
    /// The generation that gave it to its simulator, and the server's time of the first view that said so.
    handed: (u32, f64),
}

impl EntityTrack {
    /// The body of what this game simulates itself: as the newest view has it. Only when it was just given
    /// to this game, which until `render` (the server's time this game draws at) catches up has `drawn` it
    /// a little behind, it goes on from the place and the turn it was drawn at, or it would leap forward by
    /// what it goes in that time. A gap its speed does not explain is a script's move: that counts at once.
    fn own(&self, render: f64, drawn: &Body) -> Body {
        let newest = self.latest.body;
        let (generation, at) = self.handed;
        if self.latest.generation != generation || render >= at {
            return newest;
        }
        if !on_its_way(&newest, drawn, self.heard - render) {
            return newest;
        }
        Body {
            position: drawn.position,
            rotation: drawn.rotation,
            ..newest
        }
    }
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
        let before = self.offset;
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
                    catch_up: CatchUp::default(),
                    heard: at,
                });
                let offsets = (before.unwrap_or(offset), offset);
                track.take((at, *pose), late, local, offsets);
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
                    handed: (entity.generation, at),
                });
            if track.latest.simulator != entity.simulator {
                track.handed = (entity.generation, at);
            }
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
    /// (simulator, seats) as the newest view has it. One that `me`, this game's player, simulates is not
    /// drawn from the views: it is as the newest view has it, so that a change the server makes to it is
    /// there together with the generation that orders it. A little late, the game would take up the state
    /// from before the change and report the change as done. What `me` was just given goes on from where it
    /// was drawn ([`EntityTrack::own`]).
    pub fn entities(&self, local: f64, me: Option<PlayerId>) -> Vec<Shared> {
        let render = self.render_time(local);
        self.entities
            .values()
            .map(|track| {
                let own = me.is_some() && track.latest.simulator == me;
                let body = render
                    .and_then(|render| {
                        let drawn = body_at(&track.bodies, render)?;
                        Some(if own {
                            track.own(render, &drawn)
                        } else {
                            drawn
                        })
                    })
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
    /// at ([`INTERPOLATION_DELAY`] behind).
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

    /// How player `id`'s samples have been arriving; none before enough of them came.
    pub fn arrivals_of(&self, id: PlayerId) -> Option<Arrivals> {
        self.tracks.get(&id)?.delay.arrivals()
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
            .filter_map(|(id, track)| Some((*id, track.drawn(local, self.offset?)?)))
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

/// Whether the speed of something explains the gap between where it is (`newest`) and where it was or is
/// drawn, `late` milliseconds behind: it is on its way, and no script moved it.
pub fn on_its_way(newest: &Body, drawn: &Body, late: f64) -> bool {
    let fastest = speed(newest.velocity).max(speed(drawn.velocity));
    let went = fastest * (late / MILLISECONDS) as f32;
    apart(newest.position, drawn.position) <= went * GAP_OF_SPEED + GAP_AT_REST
}

/// Farther apart than a vehicle moves between two views.
fn far(a: [f32; 3], b: [f32; 3]) -> bool {
    apart(a, b) > JUMP
}

/// How far apart two places are, in metres.
fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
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
