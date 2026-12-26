// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What answering syncs costs and how it spreads over lanes, without any network: the world's
//! rules driven as the lanes drive them, everyone walking or running in crowds of several sizes.
//! Ignored by default: the figures are the machine's. `python scripts/bench-server.py` runs it
//! and compares them with the ones kept in `docs/design/bench/server-cores.json`; by hand,
//! `cargo test --release -p romevi-server --lib app::tests::lanes_load -- --ignored --nocapture`.
use std::f32::consts::{PI, TAU};
use std::sync::{Barrier, Mutex};
use std::time::{Duration, Instant};

use romevi_session::state::Sync;
use romevi_session::{Action, Deltas, Gait, Player, PlayerId, Transform, datagram};

use crate::world::entities::Lifetimes;
use crate::world::roster::Seat;
use crate::world::sight::Settings;
use crate::world::sync::SyncRules;
use crate::world::views::Viewer;
use crate::world::{Moment, World};

/// A game's pace, and its syncs a second.
const STEP: Duration = Duration::from_millis(50);
const STEPS_A_SECOND: f32 = 20.0;
/// The steps before the views are deltas of settled ones, and those measured.
const WARM_STEPS: u32 = 20;
const MEASURED_STEPS: u32 = 40;
/// The loop everyone goes round, in metres.
const CIRCLE: f32 = 10.0;
const GROUND: f32 = 30.0;
/// A crowd stands within this many metres; crowds stand so far apart that none sees another.
const CROWD: f32 = 30.0;
const SPACING: f32 = 700.0;
const CROWDS_A_ROW: usize = 16;
const CORNER: f32 = -5600.0;
/// The golden angle: any number of places spread evenly over a disc.
const GOLDEN_ANGLE: f32 = 2.399_963;
/// The syncs a lane takes in one hold of the world's lock.
const SYNCS_A_TURN: usize = 8;
const NANOS_A_MICRO: f64 = 1000.0;

struct Game {
    id: PlayerId,
    home: [f32; 2],
    angle: f32,
    turn: f32,
    gait: Gait,
    deltas: Deltas,
    viewer: Viewer,
    sequence: u32,
}

impl Game {
    /// The next step's sync, as its bytes.
    fn sync(&mut self) -> Vec<u8> {
        self.angle += self.turn;
        self.sequence += 1;
        let speed = self.turn.abs() * CIRCLE * STEPS_A_SECOND;
        let (sin, cos) = self.angle.sin_cos();
        let at = [
            self.home[0] + CIRCLE * cos,
            self.home[1] + CIRCLE * sin,
            GROUND,
        ];
        let pose = Transform::new(at, self.angle.rem_euclid(TAU) - PI)
            .unwrap()
            .with_action(Action {
                velocity: [-speed * sin, speed * cos, 0.0],
                gait: self.gait,
                flags: 0,
            })
            .unwrap();
        self.deltas.sync(0, self.sequence, Some(pose), &[])
    }
}

/// `players` in crowds of `crowd`.
fn build(players: usize, crowd: usize, start: Instant) -> (World<()>, Vec<Game>) {
    let mut world: World<()> = World::new();
    let mut games = Vec::new();
    for n in 0..players {
        let number = n as u64 + 1;
        let id = PlayerId::new(number);
        let name = format!("player{number}");
        let motion = None;
        world.players.insert(id, Player { id, name, motion });
        let mut seat = Seat::new((), number, start);
        seat.loaded = Some(world.world_epoch);
        world.seats.insert(id, seat);
        let (group, member) = (n / crowd, n % crowd);
        let (sin, cos) = (member as f32 * GOLDEN_ANGLE).sin_cos();
        let reach = CROWD * ((member as f32 + 0.5) / crowd as f32).sqrt();
        let corner = |n: usize| CORNER + n as f32 * SPACING;
        let (speed, gait) = match n % 4 {
            1 => (5.0, Gait::Run),
            _ => (1.4, Gait::Walk),
        };
        games.push(Game {
            id,
            home: [
                corner(group % CROWDS_A_ROW) + reach * cos,
                corner(group / CROWDS_A_ROW) + reach * sin,
            ],
            angle: n as f32,
            turn: speed / CIRCLE / STEPS_A_SECOND,
            gait,
            deltas: Deltas::default(),
            viewer: Viewer::default(),
            sequence: 0,
        });
    }
    (world, games)
}

/// The nanoseconds of the syncs' parts, summed.
#[derive(Clone, Copy, Default)]
struct Parts {
    syncs: u64,
    /// Waiting for the world's lock, and holding it.
    waited: u64,
    applied: u64,
    listed: u64,
    /// Outside it: reading the syncs, making the views and their datagrams.
    outside: u64,
}

impl Parts {
    fn add(&mut self, other: Self) {
        self.syncs += other.syncs;
        self.waited += other.waited;
        self.applied += other.applied;
        self.listed += other.listed;
        self.outside += other.outside;
    }

    /// Microseconds a sync of `nanos`.
    fn each(&self, nanos: u64) -> f64 {
        nanos as f64 / self.syncs as f64 / NANOS_A_MICRO
    }
}

fn nanos(since: Instant) -> u64 {
    since.elapsed().as_nanos() as u64
}

/// One turn of a lane: the next sync of each of `games`, answered as `Hub::answer_syncs` does.
fn turn(world: &Mutex<World<()>>, games: &mut [Game], moment: Moment) -> Parts {
    let mut parts = Parts::default();
    let bytes: Vec<Vec<u8>> = games.iter_mut().map(Game::sync).collect();
    let since = Instant::now();
    let syncs: Vec<Sync> = games
        .iter_mut()
        .zip(&bytes)
        .map(|(game, bytes)| game.viewer.read(bytes).unwrap())
        .collect();
    parts.outside += nanos(since);
    let since = Instant::now();
    let mut held = world.lock().unwrap();
    parts.waited += nanos(since);
    let since = Instant::now();
    let seeing: Vec<bool> = games
        .iter()
        .zip(&syncs)
        .map(|(game, sync)| {
            let (sync, rules) = ((sync, moment.now), SyncRules::default());
            held.apply_sync(game.id, sync, moment, rules, Lifetimes::default)
                .unwrap()
                .seeing
        })
        .collect();
    parts.applied += nanos(since);
    let since = Instant::now();
    let views: Vec<_> = games
        .iter()
        .zip(seeing)
        .map(|(game, seeing)| held.view_parts(game.id, seeing, moment))
        .collect();
    parts.listed += nanos(since);
    drop(held);
    for ((game, sync), mut view) in games.iter_mut().zip(&syncs).zip(views) {
        let since = Instant::now();
        let view = view.view(&mut game.viewer, &Settings::default(), sync.ack);
        let mut answer = datagram::Answer::default();
        answer
            .write(datagram::MOTION, game.sequence, &view)
            .unwrap();
        parts.outside += nanos(since);
        // The game's side is not the server's cost.
        game.deltas.view(&view).unwrap();
        parts.syncs += 1;
    }
    parts
}

/// `lanes` threads, each with its share of the players, all syncing as fast as they can, step
/// by step: the parts of all, and the syncs a second the busiest lane's time allows.
fn run(players: usize, crowd: usize, lanes: usize) -> (Parts, f64) {
    let start = Instant::now();
    let (world, games) = build(players, crowd, start);
    let world = Mutex::new(world);
    let mut shares: Vec<Vec<Game>> = (0..lanes).map(|_| Vec::new()).collect();
    for (index, game) in games.into_iter().enumerate() {
        shares[index % lanes].push(game);
    }
    let barrier = Barrier::new(lanes);
    let work = |mut mine: Vec<Game>| {
        let mut parts = Parts::default();
        for step in 0..WARM_STEPS + MEASURED_STEPS {
            barrier.wait();
            let moment = Moment {
                now: start + STEP * step,
                clock: step * STEP.as_millis() as u32,
                requires_spawn: false,
            };
            for games in mine.chunks_mut(SYNCS_A_TURN) {
                let one = turn(&world, games, moment);
                if step >= WARM_STEPS {
                    parts.add(one);
                }
            }
        }
        parts
    };
    let each: Vec<Parts> = std::thread::scope(|scope| {
        let work = &work;
        let lanes: Vec<_> = shares
            .into_iter()
            .map(|mine| scope.spawn(move || work(mine)))
            .collect();
        lanes.into_iter().map(|lane| lane.join().unwrap()).collect()
    });
    let mut all = Parts::default();
    let mut busiest = 0;
    for one in &each {
        all.add(*one);
        busiest = busiest.max(one.waited + one.applied + one.listed + one.outside);
    }
    (all, all.syncs as f64 * 1e9 / busiest as f64)
}

/// One line for the script, and for people.
fn say(name: &str, (players, crowd, lanes): (usize, usize, usize), (parts, rate): (Parts, f64)) {
    let work = parts.applied + parts.listed + parts.outside;
    println!(
        "BENCH {{\"name\": \"{name}\", \"players\": {players}, \"crowd\": {crowd}, \
         \"lanes\": {lanes}, \"syncs_a_second\": {rate:.0}, \"work_us\": {:.2}, \
         \"under_lock_us\": {:.2}, \"waited_us\": {:.2}}}",
        parts.each(work),
        parts.each(parts.applied + parts.listed),
        parts.each(parts.waited)
    );
}

#[test]
#[ignore = "a measurement"]
fn what_a_sync_costs_and_how_it_spreads_over_lanes() {
    for crowd in [1, 16, 64, 128, 256] {
        say("one lane", (512, crowd, 1), run(512, crowd, 1));
    }
    let processors = crate::app::threads::processors();
    for crowd in [16, 64] {
        for lanes in [1, 2, 4, 8, 16] {
            if lanes <= processors {
                say("spread", (2048, crowd, lanes), run(2048, crowd, lanes));
            }
        }
    }
}

#[test]
fn a_view_lists_no_more_with_two_thousand_players_than_with_a_hundred() {
    let listed = |players: usize| {
        let start = Instant::now();
        let (world, mut games) = build(players, 16, start);
        let world = Mutex::new(world);
        let moment = Moment {
            now: start,
            clock: 0,
            requires_spawn: false,
        };
        for games in games.chunks_mut(SYNCS_A_TURN) {
            turn(&world, games, moment);
        }
        let world = world.into_inner().unwrap();
        let parts = world.view_parts(PlayerId::new(1), true, moment);
        (parts.others.len(), parts.candidates.len())
    };
    assert_eq!(listed(112), (15, 0));
    assert_eq!(listed(2048), (15, 0));
}
