// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A crowd of simulated games on a development server on this PC, for load runs and for judging
//! how smoothly players and cars move through a real server. Unlike the server's `bot` command
//! its games never wait for an answer: each sends 20 updates a second on a clock of its own, as
//! the real one does, so a server that falls behind is seen falling behind. A few threads run
//! them all, which leaves the processor to the server.
//!
//! `cargo run --release -p romevi-link --example crowd -- --players 500 --group 16` prints one
//! line of JSON. `scripts/load/run.py` starts the server, gives both cores of their own and
//! reads it.

mod judge;
mod paths;
mod player;
mod record;

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_quic::{Config, Endpoint, Trust};

use judge::{judge, spread};
use paths::Moves;
use player::{Part, Player};
use record::{Counts, Record};

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// The pace of a game's updates and of its frames of speech.
const UPDATE: Duration = Duration::from_millis(50);
const SPEECH: Duration = Duration::from_millis(40);
/// The games one socket, and the two threads it has (one sends, one receives), carry when not
/// told otherwise.
const GAMES_A_SOCKET: usize = 32;
/// Groups stand this far apart, in metres, so none sees another; this many in a row.
const GROUP_SPACING: f32 = 700.0;
const GROUPS_A_ROW: usize = 16;
/// The corner the first group stands at, and the ground's height.
const CORNER: f32 = -5600.0;
const GROUND: f32 = 30.0;
/// How long the crowd settles after everyone is in, before anything is counted.
const SETTLES: Duration = Duration::from_secs(6);
/// How long everyone goes on after the counting, so that who measures can still ask the server.
const LINGERS: Duration = Duration::from_secs(4);
/// How long a receiving thread waits before it looks whether the run is over.
const LOOK: Duration = Duration::from_millis(200);
/// The step from one game's clock to the next's, as a part of the pace: the golden ratio's
/// fraction, which spreads any number of them evenly.
const CLOCK_STEP: f64 = 0.618_033_988_75;

/// What to run (`--name value`, each optional).
#[derive(Clone, Debug)]
struct Options {
    server: SocketAddr,
    players: usize,
    group: usize,
    seconds: u64,
    /// The groups whose movement is judged, and the watchers in each.
    judged: usize,
    watchers: usize,
    /// How many of each group speak.
    talkers: usize,
    /// The games that share a socket: 1 gives each an address of its own, as real players have,
    /// and two threads each.
    sharing: usize,
}

impl Options {
    fn read() -> Result<Self, Failure> {
        let mut options = Self {
            server: ([127, 0, 0, 1], 46060).into(),
            players: 16,
            group: 16,
            seconds: 20,
            judged: 4,
            watchers: 4,
            talkers: 0,
            sharing: GAMES_A_SOCKET,
        };
        let mut words = std::env::args().skip(1);
        while let Some(name) = words.next() {
            let value = words.next().ok_or(format!("{name} needs a value"))?;
            match name.as_str() {
                "--server" => options.server = value.parse()?,
                "--players" => options.players = value.parse()?,
                "--group" => options.group = value.parse()?,
                "--seconds" => options.seconds = value.parse()?,
                "--judged" => options.judged = value.parse()?,
                "--watchers" => options.watchers = value.parse()?,
                "--talkers" => options.talkers = value.parse()?,
                "--sharing" => options.sharing = value.parse::<usize>()?.max(1),
                _ => return Err(format!("{name} is no option").into()),
            }
        }
        if !options.server.ip().is_loopback() || options.players == 0 || options.group == 0 {
            return Err("a server on this PC, and at least one player and one in a group".into());
        }
        Ok(options)
    }
}

/// What every thread of the run looks at.
struct Run {
    options: Options,
    start: Instant,
    record: Record,
    joined: AtomicUsize,
    failed: AtomicUsize,
    counting: AtomicBool,
    over: AtomicBool,
    counts: Mutex<Counts>,
}

impl Run {
    /// A moment on the tool's clock, in milliseconds.
    fn ms(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.start).as_secs_f64() * 1000.0
    }

    /// The group and the place in it of player `index`.
    fn place(&self, index: usize) -> (usize, usize) {
        (index / self.options.group, index % self.options.group)
    }

    /// Player `index`'s part, and where they stand until the server spawns them.
    fn part(&self, index: usize) -> (Part, [f32; 3]) {
        let (group, member) = self.place(index);
        let noted = group < self.options.judged;
        let part = Part {
            moves: match member % 2 {
                0 => Moves::Walks,
                _ => Moves::Runs,
            },
            noted,
            // The second member rides in the first car; those after see it from outside.
            watches: noted && (1..=self.options.watchers).contains(&member),
        };
        let corner = |n: usize| CORNER + n as f32 * GROUP_SPACING;
        let (column, row) = (group % GROUPS_A_ROW, group / GROUPS_A_ROW);
        (part, [corner(column), corner(row), GROUND])
    }
}

fn main() -> Result<(), Failure> {
    let options = Options::read()?;
    let (players, seconds, sharing) = (options.players, options.seconds, options.sharing);
    let run = Arc::new(Run {
        options,
        start: Instant::now(),
        record: Record::default(),
        joined: AtomicUsize::new(0),
        failed: AtomicUsize::new(0),
        counting: AtomicBool::new(false),
        over: AtomicBool::new(false),
        counts: Mutex::default(),
    });
    let threads: Vec<_> = (0..players)
        .step_by(sharing)
        .map(|first| {
            let run = Arc::clone(&run);
            let last = (first + sharing).min(players);
            std::thread::spawn(move || {
                if let Err(error) = games(&run, first..last) {
                    eprintln!("players {first} to {last}: {error}");
                    run.failed.fetch_add(last - first, Ordering::AcqRel);
                }
            })
        })
        .collect();
    while run.joined.load(Ordering::Acquire) + run.failed.load(Ordering::Acquire) < players {
        std::thread::sleep(LOOK);
    }
    std::thread::sleep(SETTLES);
    // Who runs the server measures it between these two lines.
    println!("COUNTING");
    run.counting.store(true, Ordering::Release);
    std::thread::sleep(Duration::from_secs(seconds));
    run.counting.store(false, Ordering::Release);
    println!("COUNTED");
    std::thread::sleep(LINGERS);
    run.over.store(true, Ordering::Release);
    for thread in threads {
        let _ = thread.join();
    }
    say(&run);
    Ok(())
}

/// The run as one line of JSON.
fn say(run: &Run) {
    let mut counts = std::mem::take(&mut *run.counts.lock().expect("no bot panicked"));
    let joined = run.joined.load(Ordering::Acquire);
    let each = |count: u64| count as f64 / run.options.seconds as f64 / joined.max(1) as f64;
    let waits = spread(&mut counts.waits);
    let ages = spread(&mut counts.voice.ages);
    println!(
        "CROWD {{\"joined\": {joined}, \"failed\": {}, \"updates_a_player\": {:.2}, \
         \"views_a_player\": {:.2}, \"unread\": {}, \"view_wait_ms\": {waits}, \
         \"voice\": {{\"sent\": {}, \"heard\": {}, \"disordered\": {}, \"age_ms\": {ages}}}, \
         \"movement\": [{}]}}",
        run.failed.load(Ordering::Acquire),
        each(counts.syncs),
        each(counts.views),
        counts.unread,
        counts.voice.sent,
        counts.voice.heard,
        counts.voice.disordered,
        judge(&run.record).join(", ")
    );
}

/// The players of one socket: joined one after the other, then one thread receives for all of
/// them and this one sends.
fn games(run: &Run, indexes: std::ops::Range<usize>) -> Result<(), Failure> {
    let endpoint = Endpoint::client((Ipv4Addr::LOCALHOST, 0).into(), Config::game())?;
    let mut players: Vec<Mutex<Player>> = Vec::new();
    let mut by_connection = HashMap::new();
    let mut schedule = Vec::new();
    for index in indexes {
        let (connection, player) = match join(run, &endpoint, index) {
            Ok(joined) => joined,
            Err(error) => {
                eprintln!("player {index}: {error}");
                run.failed.fetch_add(1, Ordering::AcqRel);
                continue;
            }
        };
        by_connection.insert(connection, players.len());
        let clock = (index as f64 * CLOCK_STEP).fract();
        schedule.push((clock, UPDATE, players.len()));
        if run.place(index).1 < run.options.talkers {
            schedule.push((clock, SPEECH, players.len()));
        }
        players.push(Mutex::new(player));
        run.joined.fetch_add(1, Ordering::AcqRel);
    }
    std::thread::scope(|scope| {
        scope.spawn(|| receive(run, &endpoint, &players, &by_connection));
        send(run, &players, &schedule);
    });
    for player in players {
        let mut player = player.into_inner().expect("no bot panicked");
        let watched = player.leave();
        let mut watchers = run.record.watchers.lock().expect("no bot panicked");
        watchers.extend(watched);
        drop(watchers);
        let counts = std::mem::take(&mut player.counts);
        run.counts.lock().expect("no bot panicked").add(counts);
    }
    Ok(())
}

/// Player `index` joined, and their connection's id.
fn join(run: &Run, endpoint: &Endpoint, index: usize) -> Result<(u64, Player), Failure> {
    let quic = endpoint.connect(run.options.server, Trust::Loopback)?;
    let (group, member) = run.place(index);
    let connection = Connection::join_over(quic.clone(), &format!("g{group}b{member}"), "")?;
    let (part, at) = run.part(index);
    Ok((quic.id(), Player::enter(connection, quic, part, at)?))
}

/// Sends every player's updates and speech when they are due, each `(clock, every, player)`.
fn send(run: &Run, players: &[Mutex<Player>], schedule: &[(f64, Duration, usize)]) {
    let start = Instant::now();
    let mut due: Vec<(Instant, Duration, usize)> = schedule
        .iter()
        .map(|(clock, every, player)| (start + every.mul_f64(*clock), *every, *player))
        .collect();
    while !run.over.load(Ordering::Acquire) {
        due.sort_unstable();
        let Some((at, every, index)) = due.first_mut() else {
            return;
        };
        std::thread::sleep(at.saturating_duration_since(Instant::now()));
        let now = Instant::now();
        let (ms, counted) = (run.ms(now), run.counting.load(Ordering::Acquire));
        let mut player = players[*index].lock().expect("no bot panicked");
        let sent = if *every == UPDATE {
            player.send(&run.record, (now, ms), counted)
        } else {
            player.speak(ms, counted)
        };
        drop(player);
        *at += *every;
        if let Err(error) = sent {
            eprintln!("a player stopped: {error}");
            due.swap_remove(0);
        }
    }
}

/// Takes what arrives for every player of `endpoint`.
fn receive(
    run: &Run,
    endpoint: &Endpoint,
    players: &[Mutex<Player>],
    by_connection: &HashMap<u64, usize>,
) {
    while !run.over.load(Ordering::Acquire) {
        let Ok((connection, bytes)) = endpoint.recv_datagram(Some(Instant::now() + LOOK)) else {
            continue;
        };
        let now = Instant::now();
        let Some(index) = by_connection.get(&connection.id()) else {
            continue;
        };
        let counted = run.counting.load(Ordering::Acquire);
        let mut player = players[*index].lock().expect("no bot panicked");
        if let Err(error) = player.arrived(&bytes, (now, run.ms(now)), counted) {
            eprintln!("a datagram was not understood: {error}");
        }
    }
}
