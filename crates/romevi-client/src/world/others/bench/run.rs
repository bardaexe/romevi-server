// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One run: the player's game, the connection, the server, this game.

use std::time::{Duration, Instant};

use romevi_session::datagram::{self, Lane, MOTION, Pace, Packet, TAKEN_EARLY};
use romevi_session::entity::{Body, Detail, ENTITY_BASE, EntityId, Kind, Shared, Take};
use romevi_session::remote::Remotes;
use romevi_session::{PlayerId, Ride, Transform};

use super::network::{Chance, HERE, Line};
use super::path::Path;
use super::walker::{Ped, Stops, Task};
use crate::game::motion::{self, Kept, Task as Told};

/// How much later than it is due a game's timer may wake it, in milliseconds.
const OVERSLEEPS: f64 = 2.0;
/// How often this game looks for views between two synchronisations, in milliseconds.
const LOOK: u64 = 2;
/// The walking tasks' radius, in metres.
const TARGET_RADIUS: f32 = 0.25;
/// Any player.
const PLAYER: u64 = 4;
/// The chance's start.
const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// What moves along the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    /// A player on foot, with the stand-in that walks after them.
    OnFoot,
    /// A player in a car, judged by where they are drawn.
    Driver,
    /// A vehicle another game simulates, judged by where it is drawn.
    Vehicle,
    /// A ped another game simulates, judged by where it is drawn.
    Ped,
}

impl What {
    /// The shared entity's kind, when it is one.
    fn kind(self) -> Option<Kind> {
        match self {
            Self::OnFoot | Self::Driver => None,
            Self::Vehicle => Some(Kind::Vehicle),
            Self::Ped => Some(Kind::Ped),
        }
    }
}

/// The shared entity of `kind` that another game simulates and reported at `pose`.
fn shared(kind: Kind, pose: &Transform) -> Shared {
    Shared {
        id: EntityId::new(u64::from(ENTITY_BASE)).expect("an entity's id"),
        kind,
        model: 1,
        body: Body {
            velocity: pose.action().velocity,
            ..Body::at(pose.position(), pose.heading().to_degrees())
        },
        simulator: Some(PlayerId::new(PLAYER)),
        generation: 1,
        take: Take::ALL,
        seats: Vec::new(),
        street: false,
        event: false,
        detail: Detail::None,
    }
}

/// `pose` of a player who drives a car there.
fn riding(pose: Transform) -> Transform {
    let ride = Ride {
        model: 1,
        position: pose.position(),
        rotation: [0.0, 0.0, pose.heading().to_degrees()],
        velocity: pose.action().velocity,
        seat: romevi_session::DRIVER,
    };
    pose.with_ride(Some(ride)).expect("a car's pose")
}

/// What a run is made of.
pub(super) struct Setup<'a> {
    pub path: &'a Path,
    pub line: Line,
    /// How far apart the server takes the games' syncs.
    pub spacing: Duration,
    /// The frames a second of the player's game and of this one.
    pub theirs: f64,
    pub ours: f64,
    /// What moves; only a player on foot has a stand-in that walks after what is drawn.
    pub what: What,
    /// Whether the game puts the stand-in's feet on the ground (not while it jumps).
    pub settles: bool,
    /// How the stand-in stops.
    pub stops: Stops,
}

impl Setup<'_> {
    /// What the player's game says at `now`: where its last frame had them.
    fn sample(&self, now: f64) -> Transform {
        let step = 1000.0 / self.theirs;
        let pose = self.path.at((now / step).floor() * step).sample();
        if self.what == What::Driver {
            riding(pose)
        } else {
            pose
        }
    }
}

/// One frame of this game.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub ms: f64,
    pub ped: [f32; 3],
    pub facing: f32,
    pub put: bool,
}

/// What a run left.
pub(super) struct Ran {
    pub frames: Vec<Frame>,
    /// Samples the server took of the player's, a second.
    pub samples: f64,
    /// The playback delay at the end, in milliseconds.
    pub delay: f64,
}

/// A view as the bench sends it: the server's time and the player's newest sample.
type View = (u32, Transform);

/// One game's end of the connection.
struct Game {
    lane: Lane,
    line: Line,
    spacing: Duration,
    /// When its next synchronisation is due, and when its timer wakes it for it.
    due: f64,
    wakes: f64,
    /// Syncs on their way up and answers on their way down: when each arrives.
    up: Vec<(f64, u32, Option<Transform>)>,
    down: Vec<(f64, u32, Option<View>)>,
    /// The server's word on whether a sync may be taken now.
    pace: Pace,
    newest: u32,
}

impl Game {
    fn new((line, spacing): (Line, Duration), start: Instant, wakes: f64) -> Self {
        let mut lane = Lane::new(start);
        lane.every(spacing);
        Self {
            lane,
            line,
            spacing,
            due: wakes,
            wakes,
            up: Vec::new(),
            down: Vec::new(),
            pace: Pace::new(start),
            newest: 0,
        }
    }

    /// Its loop's turn at `now`: a sync sent when the lane allows one.
    fn turn(&mut self, now: f64, clock: Instant, pose: Option<Transform>, chance: &mut Chance) {
        self.due += self.spacing.as_secs_f64() * 1000.0;
        self.wakes = self.due + OVERSLEEPS * chance.next();
        let Ok(Some((number, _))) = self.lane.outgoing(MOTION, b"sync", clock) else {
            return;
        };
        self.lane.sent(MOTION, number, true, clock);
        if let Some(arrives) = self.line.carry(now, chance) {
            self.up.push((arrives, number, pose));
        }
    }

    /// The syncs that reach the server by `now` and are taken.
    fn taken(&mut self, now: f64, clock: Instant) -> Vec<(u32, Option<Transform>)> {
        let mut due: Vec<_> = self.up.extract_if(.., |sync| sync.0 <= now).collect();
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        due.into_iter()
            .filter(|(_, number, _)| {
                let taken = *number > self.newest && self.pace.allows(clock, TAKEN_EARLY);
                if taken {
                    self.newest = *number;
                    self.pace.went(clock, self.spacing);
                }
                taken
            })
            .map(|(_, number, pose)| (number, pose))
            .collect()
    }

    /// The server's answer to `number` sent down.
    fn answer(&mut self, now: f64, number: u32, view: Option<View>, chance: &mut Chance) {
        if let Some(arrives) = self.line.carry(now, chance) {
            self.down.push((arrives, number, view));
        }
    }

    /// The answers that reach the game by `now`, through its lane.
    fn heard(&mut self, now: f64, clock: Instant) -> Vec<View> {
        let mut due: Vec<_> = self.down.extract_if(.., |answer| answer.0 <= now).collect();
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut views = Vec::new();
        for (_, sequence, view) in due {
            let bytes = datagram::encode(&Packet {
                lane: MOTION,
                response: true,
                sequence,
                part: 0,
                count: 1,
                payload: b"view",
            })
            .expect("an answer");
            self.lane.incoming(&bytes, clock).expect("read");
            if !self.lane.take().is_empty() {
                views.extend(view);
            }
        }
        views
    }
}

/// The stand-in and what is kept to move it.
#[derive(Default)]
struct StandIn {
    ped: Ped,
    placed: bool,
    kept: Option<Kept>,
    /// It was brought somewhere this frame.
    brought: bool,
}

impl StandIn {
    fn new(stops: Stops) -> Self {
        let mut new = Self::default();
        new.ped.stops = stops;
        new
    }

    /// One frame: moved after `pose`, then the game's own step. Whether it was put by force.
    fn frame(&mut self, pose: &Transform, clock: Instant, dt: f32) -> bool {
        self.brought = false;
        if !self.placed {
            self.ped.put(pose.position(), pose.heading());
            self.placed = true;
        }
        let seen = (self.ped.at, Some(self.ped.facing));
        let step = motion::steer::follow(seen, pose, &mut self.kept, false, clock);
        match (step.place, step.heading) {
            (Some(at), Some(heading)) if step.put => self.ped.put(at, heading),
            (place, heading) => {
                if let Some(at) = place {
                    self.ped.bring(at);
                    self.brought = true;
                }
                if let Some(heading) = heading {
                    self.ped.face(heading);
                }
            }
        }
        match step.task {
            Some(Told::Walk { to, speed, heading }) => self.ped.walk(Task {
                to,
                speed,
                heading,
                radius: TARGET_RADIUS,
            }),
            Some(Told::Stand) => self.ped.stand(),
            Some(Told::Halt) => self.ped.halt(),
            Some(Told::Aim { .. }) | None => {}
        }
        self.ped.frame(dt);
        step.put
    }

    /// The game's ground under it, on `path`.
    fn settle(&mut self, path: &Path, dt: f32) {
        self.ped.settle(path.ground(self.ped.at), self.brought, dt);
    }
}

/// Run `setup` a millisecond at a time.
pub(super) fn run(setup: &Setup) -> Ran {
    let start = Instant::now();
    let clock = |ms: f64| start + Duration::from_secs_f64(ms / 1000.0);
    let mut chance = Chance(SEED);
    let mut theirs = Game::new((setup.line, setup.spacing), start, 0.0);
    let mut ours = Game::new((HERE, setup.spacing), start, 17.0);
    let (id, kind) = (PlayerId::new(PLAYER), setup.what.kind());
    let on_foot = setup.what == What::OnFoot;
    let (mut remotes, mut known, mut waiting) = (Remotes::default(), None, Vec::new());
    let mut stand_in = StandIn::new(setup.stops);
    let (mut frames, mut taken, mut drawn_at) = (Vec::new(), 0u32, 0.0f64);
    let end = f64::from(setup.path.seconds()) * 1000.0;
    for ms in 0..end as u64 {
        let now = ms as f64;
        if now >= theirs.wakes {
            theirs.turn(now, clock(now), Some(setup.sample(now)), &mut chance);
        }
        for (number, pose) in theirs.taken(now, clock(now)) {
            known = pose.or(known);
            taken += 1;
            theirs.answer(now, number, None, &mut chance);
        }
        theirs.heard(now, clock(now));
        if ms % LOOK == 0 {
            for (time, pose) in waiting.drain(..) {
                let entities: Vec<Shared> =
                    kind.map(|kind| shared(kind, &pose)).into_iter().collect();
                remotes.receive(time, now, &[(id, Some(pose))], &entities);
            }
        }
        if now >= ours.wakes {
            ours.turn(now, clock(now), None, &mut chance);
        }
        for (number, _) in ours.taken(now, clock(now)) {
            ours.answer(
                now,
                number,
                known.map(|pose| (ms as u32, pose)),
                &mut chance,
            );
        }
        waiting.extend(ours.heard(now, clock(now)));
        if now - drawn_at >= 1000.0 / setup.ours {
            let dt = ((now - drawn_at) / 1000.0) as f32;
            drawn_at = now;
            let entity = remotes.entities(now, None).first().map(|e| e.body.position);
            if let Some((_, pose)) = remotes.poses(now).first() {
                let put = on_foot && stand_in.frame(pose, clock(now), dt);
                if setup.settles {
                    stand_in.settle(setup.path, dt);
                }
                frames.push(Frame {
                    ms: now,
                    ped: if on_foot {
                        stand_in.ped.at
                    } else {
                        entity.unwrap_or(pose.position())
                    },
                    facing: stand_in.ped.facing,
                    put,
                });
            }
        }
    }
    Ran {
        frames,
        samples: f64::from(taken) / f64::from(setup.path.seconds()),
        delay: remotes.delay_of(id, end).unwrap_or_default(),
    }
}
