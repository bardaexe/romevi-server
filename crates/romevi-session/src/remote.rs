//! Other players as a game shows them: each view's samples kept on the server's clock, and a
//! pose for any moment between two of them (interpolation).
//!
//! A game draws other players [`INTERPOLATION_DELAY`] behind the server's newest state, so there
//! is nearly always a sample on each side of the moment drawn and players move smoothly between
//! updates. When updates stop it carries a player on at their last velocity for at most
//! [`MAX_EXTRAPOLATION`], then holds them still. The moment drawn, in the server's milliseconds,
//! is also what a game names when it reports a shot ([`Remotes::shown_at`]): the server judges
//! the hit against where the target was then.

use std::collections::{BTreeMap, VecDeque};

use crate::{Action, PlayerId, Ride, Transform};

/// How far behind the newest state other players are drawn, in milliseconds: two updates.
pub const INTERPOLATION_DELAY: f64 = 100.0;
/// How long a player is carried on at their last velocity when updates stop.
pub const MAX_EXTRAPOLATION: f64 = 250.0;
/// Samples kept for each player: a second at 20 a second.
const KEPT: usize = 20;
/// How fast the clock estimate lets the network grow slower, in milliseconds a view.
const DRIFT: f64 = 0.05;

struct Track {
    samples: VecDeque<(f64, Transform)>,
}

/// The players in range, with their recent samples, and the server's clock as this game sees it.
#[derive(Default)]
pub struct Remotes {
    tracks: BTreeMap<PlayerId, Track>,
    /// The server's milliseconds minus this game's: the earliest arrival seen.
    offset: Option<f64>,
    /// The newest server time, unwrapped.
    newest: Option<(u32, f64)>,
}

impl Remotes {
    /// One view from the server: its clock (`time`, the server's milliseconds) and every player
    /// in range. `local` is this game's milliseconds when it arrived. A player the view does not
    /// list, or lists without a pose, is gone.
    pub fn receive(&mut self, time: u32, local: f64, players: &[(PlayerId, Option<Transform>)]) {
        let at = self.unwrap(time);
        if self.newest.is_some_and(|(_, newest)| at < newest) {
            // An older view arriving late: its samples are history; the list of who is in
            // range is the newer view's.
            for (id, pose) in players {
                if let (Some(track), Some(pose)) = (self.tracks.get_mut(id), pose) {
                    insert(&mut track.samples, at, *pose);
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

    fn unwrap(&self, time: u32) -> f64 {
        match self.newest {
            None => f64::from(time),
            Some((raw, at)) => at + f64::from(time.wrapping_sub(raw) as i32),
        }
    }
}

fn insert(samples: &mut VecDeque<(f64, Transform)>, at: f64, pose: Transform) {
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
    let delta = (b - a + 180.0).rem_euclid(360.0) - 180.0;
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
        let ahead = ((time - at).min(MAX_EXTRAPOLATION) / 1000.0) as f32;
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
        remotes.receive(0, 0.0, &[(a, at(0.0, 3.0, 0.0)), (b, at(5.0, 0.0, 0.0))]);
        remotes.receive(100, 100.0, &[(a, at(0.0, -3.0, 0.0)), (b, None)]);
        let poses = remotes.poses(150.0);
        assert_eq!(poses.len(), 1, "b has no pose any more");
        // Half way from 3.0 to -3.0 the short way is past π, not 0.
        let heading = poses[0].1.heading();
        assert!(heading.abs() > 3.1, "{heading}");
        remotes.receive(150, 150.0, &[]);
        assert!(remotes.poses(200.0).is_empty());
    }

    #[test]
    fn a_late_view_adds_history_without_bringing_anyone_back() {
        let (a, b) = (PlayerId::new(2), PlayerId::new(3));
        let mut remotes = Remotes::default();
        remotes.receive(u32::MAX - 49, 0.0, &[(a, at(0.0, 0.0, 0.0))]);
        // The server's clock wraps: 50 ms later is 0.
        remotes.receive(50, 100.0, &[(a, at(2.0, 0.0, 0.0))]);
        remotes.receive(0, 101.0, &[(a, at(1.0, 0.0, 0.0)), (b, at(9.0, 0.0, 0.0))]);
        // Drawn 50 ms after the first view: the late one's sample.
        let poses = remotes.poses(150.0);
        assert_eq!(poses.len(), 1);
        assert!((poses[0].1.position()[0] - 1.0).abs() < 1e-4);
    }
}
