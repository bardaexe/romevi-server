// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One run: the player's game, the connection, the server, this game.

use std::time::{Duration, Instant};

use romevi_session::datagram::{self, Lane, MOTION, Packet};
use romevi_session::remote::Remotes;
use romevi_session::{PlayerId, Transform};

use super::network::{Chance, HERE, Line};
use super::path::Path;
use super::walker::{Ped, Task};
use crate::game::motion::{self, Move};

/// A game's synchronisation loop, in milliseconds, and how much later its timer may wake it.
const LOOP: f64 = 50.0;
const OVERSLEEPS: f64 = 2.0;
/// Any player.
const PLAYER: u64 = 4;
/// The chance's start.
const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// What a run is made of.
pub(super) struct Setup<'a> {
    pub path: &'a Path,
    pub line: Line,
    /// The frames a second of the player's game and of this one.
    pub theirs: f64,
    pub ours: f64,
    /// Whether the stand-in walks after what is drawn; a car's copy is judged by what is drawn.
    pub on_foot: bool,
}

/// One frame of this game.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub ms: f64,
    pub drawn: [f32; 3],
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

/// The heading a game sends of a ped the native says faces `native`.
pub(super) fn sent_heading(native: f32) -> f32 {
    native.to_radians()
}

/// The server's word on whether a sync may be taken now.
#[derive(Default)]
struct Gate {
    next: f64,
}

impl Gate {
    fn take(&mut self, now: f64) -> bool {
        let taken = now >= self.next;
        if taken {
            self.next = now + LOOP;
        }
        taken
    }
}

/// One game's end of the connection.
struct Game {
    lane: Lane,
    line: Line,
    wakes: f64,
    /// Syncs on their way up and answers on their way down: when each arrives.
    up: Vec<(f64, u32, Option<Transform>)>,
    down: Vec<(f64, u32, Option<(u32, Transform)>)>,
    gate: Gate,
    newest: u32,
}

impl Game {
    fn new(line: Line, start: Instant, wakes: f64) -> Self {
        Self {
            lane: Lane::new(start),
            line,
            wakes,
            up: Vec::new(),
            down: Vec::new(),
            gate: Gate::default(),
            newest: 0,
        }
    }

    /// Its loop's turn at `now`: a sync sent when the lane allows one.
    fn turn(&mut self, now: f64, clock: Instant, pose: Option<Transform>, chance: &mut Chance) {
        self.wakes = now + LOOP + OVERSLEEPS * chance.next();
        let Ok(Some((number, _))) = self.lane.outgoing(MOTION, b"sync", clock) else {
            return;
        };
        self.lane.sent(MOTION, number, true, clock);
        if let Some(arrives) = self.line.carry(now, chance) {
            self.up.push((arrives, number, pose));
        }
    }

    /// The syncs that reach the server by `now` and are taken.
    fn taken(&mut self, now: f64) -> Vec<(u32, Option<Transform>)> {
        let mut due: Vec<_> = self.up.extract_if(.., |sync| sync.0 <= now).collect();
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        due.into_iter()
            .filter(|(_, number, _)| {
                let taken = *number > self.newest && self.gate.take(now);
                if taken {
                    self.newest = *number;
                }
                taken
            })
            .map(|(_, number, pose)| (number, pose))
            .collect()
    }

    /// The server's answer to `number` sent down.
    fn answer(
        &mut self,
        now: f64,
        number: u32,
        view: Option<(u32, Transform)>,
        chance: &mut Chance,
    ) {
        if let Some(arrives) = self.line.carry(now, chance) {
            self.down.push((arrives, number, view));
        }
    }

    /// The answers that reach the game by `now`, through its lane.
    fn heard(&mut self, now: f64, clock: Instant) -> Vec<(u32, Transform)> {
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
    tasked: Option<f64>,
}

impl StandIn {
    /// One frame: moved after `pose`, then the game's own step. Whether it was put by force.
    fn frame(&mut self, pose: &Transform, now: f64, dt: f32) -> bool {
        if !self.placed {
            self.ped.put(pose.position(), pose.heading().to_degrees());
            self.placed = true;
        }
        let since = self
            .tasked
            .map(|at| Duration::from_secs_f64((now - at) / 1000.0));
        let told = motion::plan((self.ped.at, Some(self.ped.facing)), pose, since);
        let put = matches!(told, Move::Snap { .. });
        match told {
            Move::Snap { at, heading } => {
                self.ped.put(at, heading);
                self.tasked = None;
            }
            Move::Walk { to, speed, heading } => {
                self.ped.walk(Task {
                    to,
                    speed,
                    heading: heading.to_radians(),
                    radius: 0.25,
                });
                self.tasked = Some(now);
            }
            Move::Face { heading } => {
                self.ped.face(heading);
                self.tasked = Some(now);
            }
            Move::Aim { .. } | Move::Hold => {}
        }
        self.ped.frame(dt);
        put
    }
}

/// Run `setup` a millisecond at a time.
pub(super) fn run(setup: &Setup) -> Ran {
    let start = Instant::now();
    let clock = |ms: f64| start + Duration::from_secs_f64(ms / 1000.0);
    let mut chance = Chance(SEED);
    let mut theirs = Game::new(setup.line, start, 0.0);
    let mut ours = Game::new(HERE, start, 17.0);
    let id = PlayerId::new(PLAYER);
    let (mut remotes, mut known) = (Remotes::default(), None);
    let mut waiting = Vec::new();
    let mut stand_in = StandIn::default();
    let (mut frames, mut taken, mut drawn_at) = (Vec::new(), 0u32, 0.0f64);
    let end = f64::from(setup.path.seconds()) * 1000.0;
    for ms in 0..end as u64 {
        let now = ms as f64;
        if now >= theirs.wakes {
            let step = 1000.0 / setup.theirs;
            let sampled = (now / step).floor() * step;
            let pose = setup.path.at(sampled).sample();
            theirs.turn(now, clock(now), Some(pose), &mut chance);
        }
        for (number, pose) in theirs.taken(now) {
            known = pose.or(known);
            taken += 1;
            theirs.answer(now, number, None, &mut chance);
        }
        theirs.heard(now, clock(now));
        if now >= ours.wakes {
            // The views that came since the last turn are read now, once a loop.
            for (time, pose) in waiting.drain(..) {
                remotes.receive(time, now, &[(id, Some(pose))], &[]);
            }
            ours.turn(now, clock(now), None, &mut chance);
        }
        for (number, _) in ours.taken(now) {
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
            if let Some((_, pose)) = remotes.poses(now).first() {
                let put = setup.on_foot && stand_in.frame(pose, now, dt);
                frames.push(Frame {
                    ms: now,
                    drawn: pose.position(),
                    ped: if setup.on_foot {
                        stand_in.ped.at
                    } else {
                        pose.position()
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
