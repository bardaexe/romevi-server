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

use crate::entity::{Body, EntityId, FULL_TURN_DEGREES, HALF_TURN_DEGREES, Shared};
use crate::{Action, PlayerId, Ride, Transform};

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

/// Where the bodies put an entity at `time`.
fn body_at(bodies: &VecDeque<(f64, Body)>, time: f64) -> Option<Body> {
    let (first_at, first) = *bodies.front()?;
    if time <= first_at {
        return Some(first);
    }
    let after = bodies.partition_point(|(at, _)| *at <= time);
    if after == bodies.len() {
        let (at, last) = *bodies.back()?;
        let ahead = ((time - at).min(MAX_EXTRAPOLATION) / MS_PER_SECOND) as f32;
        return Some(Body {
            position: std::array::from_fn(|i| last.position[i] + last.velocity[i] * ahead),
            ..last
        });
    }
    let (a_at, a) = bodies[after - 1];
    let (b_at, b) = bodies[after];
    let t = ((time - a_at) / (b_at - a_at)) as f32;
    Some(Body {
        position: lerp3(a.position, b.position, t),
        rotation: std::array::from_fn(|i| lerp_degrees(a.rotation[i], b.rotation[i], t)),
        velocity: lerp3(a.velocity, b.velocity, t),
        engine: lerp(a.engine, b.engine, t),
        body: lerp(a.body, b.body, t),
        flags: a.flags,
    })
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

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

/// The shorter way round, in radians.
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let delta = (b - a + PI).rem_euclid(TAU) - PI;
    let angle = a + delta * t;
    (angle + PI).rem_euclid(TAU) - PI
}

/// The shorter way round, in degrees.
fn lerp_degrees(a: f32, b: f32, t: f32) -> f32 {
    let delta = (b - a + HALF_TURN_DEGREES).rem_euclid(FULL_TURN_DEGREES) - HALF_TURN_DEGREES;
    a + delta * t
}

/// Where the samples put a player at `time`.
fn pose_at(samples: &VecDeque<(f64, Transform)>, time: f64) -> Option<Transform> {
    let (first_at, first) = *samples.front()?;
    if time <= first_at {
        return Some(first);
    }
    let after = samples.partition_point(|(at, _)| *at <= time);
    if after == samples.len() {
        let (at, last) = *samples.back()?;
        let ahead = ((time - at).min(MAX_EXTRAPOLATION) / MS_PER_SECOND) as f32;
        let velocity = last.action().velocity;
        let position = std::array::from_fn(|i| last.position()[i] + velocity[i] * ahead);
        return moved(last, last, position, last.heading(), 0.0);
    }
    let (a_at, a) = samples[after - 1];
    let (b_at, b) = samples[after];
    let t = ((time - a_at) / (b_at - a_at)) as f32;
    moved(
        a,
        b,
        lerp3(a.position(), b.position(), t),
        lerp_angle(a.heading(), b.heading(), t),
        t,
    )
}

/// `a` moved to `position` and `heading`, its velocity and ride blended towards `b` by `t`. What
/// cannot be blended (gait, actions, seat, weapon) is `a`'s until `b` is reached.
fn moved(
    a: Transform,
    b: Transform,
    position: [f32; 3],
    heading: f32,
    t: f32,
) -> Option<Transform> {
    let ride = match (a.ride(), b.ride()) {
        (Some(ra), Some(rb)) if ra.model == rb.model && ra.seat == rb.seat => Some(Ride {
            position: lerp3(ra.position, rb.position, t),
            rotation: std::array::from_fn(|i| lerp_degrees(ra.rotation[i], rb.rotation[i], t)),
            velocity: lerp3(ra.velocity, rb.velocity, t),
            ..ra
        }),
        (ride, _) => ride,
    };
    Transform::new(position, heading)
        .ok()?
        .with_action(Action {
            velocity: lerp3(a.action().velocity, b.action().velocity, t),
            ..a.action()
        })
        .ok()?
        .with_model(a.model())
        .with_ride(ride)
        .ok()?
        .with_combat(a.combat())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, heading: f32, vx: f32) -> Option<Transform> {
        Transform::new([x, 0.0, 0.0], heading)
            .unwrap()
            .with_action(Action {
                velocity: [vx, 0.0, 0.0],
                ..Action::default()
            })
            .ok()
    }

    #[test]
    fn players_move_smoothly_between_views_and_stop_after_a_while() {
        let id = PlayerId::new(2);
        let mut remotes = Remotes::default();
        // Views every 50 ms of the server's clock, arriving 30 ms after they were made.
        for n in 0..4u32 {
            let time = 1000 + n * 50;
            remotes.receive(
                time,
                f64::from(time) - 970.0,
                &[(id, at(n as f32, 0.0, 20.0))],
                &[],
            );
        }
        // This game's 210 ms is the server's 1180: drawn at 1080, between x 1 and 2.
        let poses = remotes.poses(210.0);
        assert_eq!(poses.len(), 1);
        assert!((poses[0].1.position()[0] - 1.6).abs() < 1e-4);
        assert_eq!(remotes.shown_at(210.0), Some(1080));
        // Long after the last view: carried on 250 ms at 20 m/s, then still.
        let later = remotes.poses(1000.0)[0].1.position()[0];
        assert!((later - (3.0 + 5.0)).abs() < 1e-3, "{later}");
    }

    #[test]
    fn headings_turn_the_short_way_and_players_out_of_range_go() {
        let (a, b) = (PlayerId::new(2), PlayerId::new(3));
        let mut remotes = Remotes::default();
        remotes.receive(
            0,
            0.0,
            &[(a, at(0.0, 3.0, 0.0)), (b, at(5.0, 0.0, 0.0))],
            &[],
        );
        remotes.receive(100, 100.0, &[(a, at(0.0, -3.0, 0.0)), (b, None)], &[]);
        let poses = remotes.poses(150.0);
        assert_eq!(poses.len(), 1, "b has no pose any more");
        // Half way from 3.0 to -3.0 the short way is past π, not 0.
        let heading = poses[0].1.heading();
        assert!(heading.abs() > 3.1, "{heading}");
        remotes.receive(150, 150.0, &[], &[]);
        assert!(remotes.poses(200.0).is_empty());
    }

    #[test]
    fn a_late_view_adds_history_without_bringing_anyone_back() {
        let (a, b) = (PlayerId::new(2), PlayerId::new(3));
        let mut remotes = Remotes::default();
        remotes.receive(u32::MAX - 49, 0.0, &[(a, at(0.0, 0.0, 0.0))], &[]);
        // The server's clock wraps: 50 ms later is 0.
        remotes.receive(50, 100.0, &[(a, at(2.0, 0.0, 0.0))], &[]);
        remotes.receive(
            0,
            101.0,
            &[(a, at(1.0, 0.0, 0.0)), (b, at(9.0, 0.0, 0.0))],
            &[],
        );
        // Drawn 50 ms after the first view: the late one's sample.
        let poses = remotes.poses(150.0);
        assert_eq!(poses.len(), 1);
        assert!((poses[0].1.position()[0] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn a_player_s_newest_sample_has_an_age() {
        let (a, b) = (PlayerId::new(2), PlayerId::new(3));
        let mut remotes = Remotes::default();
        assert_eq!(remotes.age(a, 0.0), None);
        // A view made at the server's 1000 ms arrives at this game's 30 ms.
        remotes.receive(1000, 30.0, &[(a, at(0.0, 0.0, 0.0))], &[]);
        assert_eq!(remotes.age(a, 30.0), Some(0.0));
        // No new view: 400 ms on, the sample is 400 ms old.
        assert_eq!(remotes.age(a, 430.0), Some(400.0));
        assert_eq!(remotes.age(b, 430.0), None, "b was never listed");
    }

    #[test]
    fn entities_glide_between_views_and_decisions_apply_at_once() {
        use crate::entity::{ENTITY_BASE, Kind};
        let id = EntityId::new(u64::from(ENTITY_BASE)).unwrap();
        let car = |x: f32, simulator: Option<u64>, generation: u32| Shared {
            id,
            kind: Kind::Vehicle,
            model: 7,
            body: Body {
                velocity: [20.0, 0.0, 0.0],
                ..Body::at([x, 0.0, 0.0], 0.0)
            },
            simulator: simulator.map(PlayerId::new),
            generation,
            seats: vec![],
            street: false,
            detail: crate::entity::Detail::None,
        };
        let mut remotes = Remotes::default();
        for n in 0..4u32 {
            let time = 1000 + n * 50;
            let simulator = (n == 3).then_some(2);
            remotes.receive(
                time,
                f64::from(time) - 970.0,
                &[],
                &[car(n as f32, simulator, 1)],
            );
        }
        let shown = remotes.entities(210.0);
        assert_eq!(shown.len(), 1);
        // Drawn 100 ms behind, between the second and third views...
        assert!((shown[0].body.position[0] - 1.6).abs() < 1e-4);
        // ...but who simulates it is the newest view's.
        assert_eq!(shown[0].simulator, Some(PlayerId::new(2)));
        // A new generation that put it elsewhere is not blended into.
        remotes.receive(1200, 230.0, &[], &[car(500.0, Some(2), 2)]);
        assert!((remotes.entities(330.0)[0].body.position[0] - 500.0).abs() < 1e-3);
        // Gone from the view: gone.
        remotes.receive(1250, 280.0, &[], &[]);
        assert!(remotes.entities(380.0).is_empty());
    }
}
