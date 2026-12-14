//! What the shared world costs at 8, 32, 64 and 128 players with populated streets: headless games
//! on loopback TCP, each syncing every 50 ms as the game does, walking, proposing what its
//! population made in its cells and reporting what it simulates. The population is pedestrians
//! and single drivers' cars, or car parks and full cars (parked empty cars, and cars with a
//! driver and three passengers). Ignored by default; run with
//! `cargo test --release -p romevi-server --lib streets::load -- --ignored --nocapture`.
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use romevi_session::entity::{Kind, PackedBody, Report, status};
use romevi_session::packet::{Ambient, MAX_STREET_PROPOSALS, ToServer};
use romevi_session::{Connection, DRIVER, Listener, PlayerId, Transform};

use crate::entities;

const TICK: Duration = Duration::from_millis(50);
/// Threads driving the games.
const DRIVERS: usize = 4;

/// Where the players are: all within 100 m of one another (everyone sees everyone), or in
/// groups of four 600 m apart.
#[derive(Clone, Copy, Debug)]
enum Layout {
    Crowded,
    Spread,
}

/// What the games' population makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mix {
    /// Pedestrians, and cars proposed without their people.
    Walkers,
    /// Parked empty cars, and cars with a driver and three passengers.
    CarParks,
}

struct Game {
    mix: Mix,
    connection: Connection,
    stream: Listener,
    id: PlayerId,
    sequence: u32,
    home: [f32; 2],
    angle: f32,
    simulated: Vec<Report>,
    reference: u32,
    shown: usize,
}

/// A small generator, so runs repeat.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

impl Game {
    fn at(&self) -> [f32; 3] {
        [
            self.home[0] + 10.0 * self.angle.cos(),
            self.home[1] + 10.0 * self.angle.sin(),
            0.0,
        ]
    }

    fn sync(&mut self) {
        self.sequence += 1;
        self.angle += 0.0075;
        // What it simulates moves on; the reports go round, MAX_REPORTS a sync.
        for report in &mut self.simulated {
            if let Ok(mut body) = report.body.unpack() {
                body.position[0] += 0.07;
                if let Ok(packed) = PackedBody::pack(&body) {
                    report.body = packed;
                }
            }
        }
        if !self.simulated.is_empty() {
            let turn = self.sequence as usize % self.simulated.len();
            self.simulated.rotate_left(turn);
        }
        let pose = Transform::new(self.at(), 0.0).unwrap();
        let updates = self
            .connection
            .synchronize_with(0, self.sequence, Some(pose), &self.simulated)
            .unwrap();
        if let Some(update) = updates.last() {
            self.shown = update.entities.len();
            let mine: Vec<Report> = update
                .entities
                .iter()
                .filter(|e| e.simulator == Some(self.id))
                .filter_map(|e| {
                    Some(Report {
                        id: e.id,
                        generation: e.generation,
                        body: PackedBody::pack(&e.body).ok()?,
                    })
                })
                .collect();
            // Keep the bodies this game moved; take up new ones and new generations.
            let old = std::mem::take(&mut self.simulated);
            self.simulated = mine
                .into_iter()
                .map(|report| {
                    old.iter()
                        .find(|o| o.id == report.id && o.generation == report.generation)
                        .copied()
                        .unwrap_or(report)
                })
                .collect();
        }
        while self.stream.take().is_some() {}
    }

    /// Propose what "its population made" near its player, in its cells.
    fn propose(&mut self, cells: &[(i32, i32)], random: &mut Random) {
        let at = self.at();
        let mut entities = Vec::new();
        for attempt in 0..64 {
            if entities.len() >= MAX_STREET_PROPOSALS / 2 {
                break;
            }
            let (angle, reach) = (random.next() * std::f32::consts::TAU, random.next() * 140.0);
            let position = [
                at[0] + reach * angle.cos(),
                at[1] + reach * angle.sin(),
                0.0,
            ];
            if !cells.contains(&entities::cell_of(position)) {
                continue;
            }
            self.reference += 1;
            let vehicle = attempt % 3 == 0;
            let one = Ambient {
                reference: self.reference,
                kind: if vehicle { Kind::Vehicle } else { Kind::Ped }.code(),
                model: if vehicle { 0xC0FFEE } else { 0xBEEF },
                position,
                rotation: [0.0, 0.0, angle.to_degrees()],
                velocity: [1.4, 0.0, 0.0],
                engine: if vehicle { 1000.0 } else { 200.0 },
                body: if vehicle { 1000.0 } else { 0.0 },
                flags: 0,
                seat: None,
                appearance: Default::default(),
            };
            if self.mix == Mix::Walkers || !vehicle {
                entities.push(one);
                continue;
            }
            // A car park's car, or a full car.
            if attempt % 2 == 0 {
                entities.push(Ambient {
                    velocity: [0.0; 3],
                    flags: status::PARKED,
                    ..one
                });
                continue;
            }
            if entities.len() + 5 > MAX_STREET_PROPOSALS {
                continue;
            }
            let car = one.reference;
            entities.push(one);
            for seat in DRIVER..3 {
                self.reference += 1;
                entities.push(Ambient {
                    reference: self.reference,
                    kind: Kind::Ped.code(),
                    model: 0xBEEF,
                    engine: 200.0,
                    body: 0.0,
                    seat: Some((car, seat)),
                    ..one
                });
            }
        }
        if !entities.is_empty() {
            self.connection
                .push(&ToServer::Street { entities })
                .unwrap();
        }
    }
}

struct Row {
    players: usize,
    layout: Layout,
    mix: Mix,
    syncs_per_second: f64,
    micros_per_sync: f64,
    core_share: f64,
    /// The part of a sync under the world's lock, and the share of the time it is held: one
    /// sync at a time holds it, so at 100 % syncs queue.
    locked_per_sync: f64,
    lock_share: f64,
    in_per_player: f64,
    out_per_player: f64,
    streets: usize,
    shown: f64,
}

fn run(players: usize, layout: Layout, mix: Mix, warm: Duration, measure: Duration) -> Row {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: players.max(2),
        key: String::new(),
    })
    .unwrap();
    let listener = server.listener.try_clone().unwrap();
    let shared = Arc::clone(&server.shared);
    let serving = Arc::clone(&shared);
    thread::spawn(move || {
        for socket in listener.incoming().flatten() {
            let shared = Arc::clone(&serving);
            thread::spawn(move || {
                let _ = shared.serve(socket);
            });
        }
    });
    let address = server.local_addr().unwrap();
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    // Games joined earlier keep syncing while the others join (a connection idle 5 s ends).
    let mut games: Vec<Game> = Vec::new();
    let mut kept = Instant::now();
    for i in 0..players {
        let game = {
            let mut connection = Connection::join(address, &format!("load{i}"), "").unwrap();
            connection.report_loaded(0).unwrap();
            let stream = connection.listen().unwrap();
            let home = match layout {
                Layout::Crowded => {
                    let (angle, reach) = (random.next() * std::f32::consts::TAU, random.next());
                    [50.0 * reach * angle.cos(), 50.0 * reach * angle.sin()]
                }
                Layout::Spread => [
                    (i / 4) as f32 * 600.0 + (i % 2) as f32 * 30.0,
                    (i % 4 / 2) as f32 * 30.0,
                ],
            };
            Game {
                mix,
                id: connection.player_id,
                connection,
                stream,
                sequence: 0,
                home,
                angle: i as f32,
                simulated: Vec::new(),
                reference: 0,
                shown: 0,
            }
        };
        games.push(game);
        if kept.elapsed() > Duration::from_secs(1) {
            games.iter_mut().for_each(Game::sync);
            kept = Instant::now();
        }
    }
    // Drivers, each syncing its share of the games (16 at most) every 50 ms.
    let started = Instant::now();
    let stop = started + warm + measure;
    let mut drivers = Vec::new();
    let share = players.div_ceil(DRIVERS.max(players / 16));
    while !games.is_empty() {
        let mine: Vec<Game> = games.drain(..share.min(games.len())).collect();
        let shared = Arc::clone(&shared);
        let mut random = Random(random.0 ^ ((drivers.len() as u64 + 1) * 0x2545_F491_4F6C_DD1D));
        drivers.push(thread::spawn(move || {
            let mut games = mine;
            let mut tick = 0u64;
            while Instant::now() < stop {
                let due = started + TICK * u32::try_from(tick).unwrap();
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    thread::sleep(wait);
                }
                tick += 1;
                for (index, game) in games.iter_mut().enumerate() {
                    game.sync();
                    // Each game proposes once a second, in turn.
                    if (tick + index as u64).is_multiple_of(20) {
                        let cells = shared.lobby.lock().unwrap().entities.streets.of(game.id);
                        game.propose(&cells, &mut random);
                    }
                }
            }
            games.iter().map(|g| g.shown).sum::<usize>()
        }));
    }
    thread::sleep((started + warm).saturating_duration_since(Instant::now()));
    let (from, before) = (Instant::now(), shared.load.read());
    thread::sleep(stop.saturating_duration_since(Instant::now()));
    let (to, after) = (Instant::now(), shared.load.read());
    let shown: usize = drivers.into_iter().map(|d| d.join().unwrap()).sum();
    let seconds = to.duration_since(from).as_secs_f64();
    let delta = |i: usize| (after[i] - before[i]) as f64;
    let streets = shared
        .lobby
        .lock()
        .unwrap()
        .entities
        .all()
        .filter(|e| e.ambient())
        .count();
    Row {
        players,
        layout,
        mix,
        syncs_per_second: delta(0) / seconds,
        micros_per_sync: delta(1) / delta(0) / 1000.0,
        core_share: delta(1) / 1e9 / seconds,
        locked_per_sync: delta(2) / delta(0) / 1000.0,
        lock_share: delta(2) / 1e9 / seconds,
        in_per_player: delta(3) / seconds / players as f64,
        out_per_player: delta(4) / seconds / players as f64,
        streets,
        shown: shown as f64 / players as f64,
    }
}

#[test]
#[ignore = "a measurement: run it in release with --ignored --nocapture"]
fn cost_at_8_32_64_and_128_players() {
    crate::log::set_level(crate::log::Level::Warn);
    println!(
        "players layout   mix       syncs/s  µs/sync  core%  locked µs  lock%  in B/s/player  out B/s/player  street entities  shown/view"
    );
    let runs = [
        (Layout::Spread, Mix::Walkers),
        (Layout::Crowded, Mix::Walkers),
        (Layout::Crowded, Mix::CarParks),
    ];
    for (layout, mix) in runs {
        for players in [8, 32, 64, 128] {
            let row = run(
                players,
                layout,
                mix,
                Duration::from_secs(8),
                Duration::from_secs(10),
            );
            println!(
                "{:>7} {:<8} {:<8} {:>7.0} {:>8.1} {:>6.1} {:>10.1} {:>6.1} {:>14.0} {:>15.0} {:>16} {:>11.1}",
                row.players,
                format!("{:?}", row.layout),
                format!("{:?}", row.mix),
                row.syncs_per_second,
                row.micros_per_sync,
                row.core_share * 100.0,
                row.locked_per_sync,
                row.lock_share * 100.0,
                row.in_per_player,
                row.out_per_player,
                row.streets,
                row.shown,
            );
        }
    }
}
