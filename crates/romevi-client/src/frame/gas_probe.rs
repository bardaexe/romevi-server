// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The development probe for the game's gas stations (`romevi_game::gas_probe`; nothing unless
//! `ROMEVI_WORLD_PROBE` says `gas-stations`), in `framework.log`:
//!
//! - each start of the game's shop service that was looked at, with the kind of place found and
//!   where the player stood, once for each kind and stretch of the map ([`STRETCH`]);
//! - each gas station's thread as it begins and as it is gone;
//! - the tank of the vehicle nearest to the player and the player's money, when either changes
//!   and every [`TELL_EVERY`] while a gas station's thread runs.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::fuel::Tank;
use romevi_game::gas_probe::Looked;
use romevi_game::image::Image;
use romevi_game::pools::{self, VEHICLE};
use romevi_game::shop_type::{Found, GAS_STATION};

use super::probe::place;
use crate::game::Game;

/// The side of the squares a refused start is told once in, in metres.
const STRETCH: f32 = 50.0;
/// How often the tank and the money are read, and told while nothing changes.
const READ_EVERY: Duration = Duration::from_millis(500);
const TELL_EVERY: Duration = Duration::from_secs(10);
/// How near a vehicle must be for its tank to be told, in metres.
const NEAR: f32 = 8.0;
/// A tank's change that is told: more than a running engine takes between two reads.
const TOLD_CHANGE: f32 = 0.01;

type Position = [f32; 3];
type Money = (i64, i64);

/// What the player has beside them: the nearest vehicle and its tank, and the money.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reading {
    /// The vehicle's handle and its tank.
    vehicle: Option<(u32, Tank)>,
    money: Option<Money>,
}

#[derive(Default)]
struct Watch {
    /// The kinds told already, each with the square it was told in.
    told: BTreeSet<(Option<u32>, [i32; 2])>,
    running: Vec<u32>,
    read_at: Option<Instant>,
    said: Option<(Instant, Reading)>,
}

impl Watch {
    const fn new() -> Self {
        Self {
            told: BTreeSet::new(),
            running: Vec::new(),
            read_at: None,
            said: None,
        }
    }

    /// Whether this start is worth a line: one that went through always, a refused one once for
    /// its kind in this square.
    fn worth_telling(&mut self, looked: &Looked, player: Option<Position>) -> bool {
        let square = player.map_or([0; 2], |[x, y, _]| {
            [x, y].map(|along| (along / STRETCH).floor() as i32)
        });
        looked.thread != 0 || self.told.insert((looked.found.kind(), square))
    }

    /// The threads that began and those that are gone, now that `running` run.
    fn threads(&mut self, running: Vec<u32>) -> (Vec<u32>, Vec<u32>) {
        let missing = |from: &[u32], of: &[u32]| -> Vec<u32> {
            of.iter().copied().filter(|id| !from.contains(id)).collect()
        };
        let began = missing(&self.running, &running);
        let gone = missing(&running, &self.running);
        self.running = running;
        (began, gone)
    }

    /// Whether it is time to read again.
    fn due(&mut self, now: Instant) -> bool {
        let due = self
            .read_at
            .is_none_or(|at| now.saturating_duration_since(at) >= READ_EVERY);
        if due {
            self.read_at = Some(now);
        }
        due
    }

    /// Whether `reading` is worth a line.
    fn says(&mut self, reading: Reading, now: Instant) -> bool {
        let tell = match &self.said {
            None => true,
            Some((at, said)) => {
                said.money != reading.money
                    || tank_changed(said.vehicle, reading.vehicle)
                    || (!self.running.is_empty()
                        && now.saturating_duration_since(*at) >= TELL_EVERY)
            }
        };
        if tell {
            self.said = Some((now, reading));
        }
        tell
    }
}

/// Whether the tank beside the player is another vehicle's, or its level moved enough to tell.
fn tank_changed(said: Option<(u32, Tank)>, now: Option<(u32, Tank)>) -> bool {
    match (said, now) {
        (Some((one, was)), Some((other, is))) => {
            one != other || (was.fraction() - is.fraction()).abs() > TOLD_CHANGE
        }
        (None, None) => false,
        _ => true,
    }
}

static WATCH: Mutex<Watch> = Mutex::new(Watch::new());

/// Once a frame.
pub(super) fn watch(game: &Game, now: Instant) {
    if !romevi_game::probe::gas_stations() {
        return;
    }
    let image = game.image();
    let player = romevi_game::player::local(image).map(|pose| pose.position);
    let threads = romevi_game::script::threads(image);
    let running =
        romevi_game::gas_probe::running(|id| threads.iter().any(|thread| thread.id == id));
    let Ok(mut watch) = WATCH.lock() else {
        return;
    };
    for looked in romevi_game::gas_probe::looked() {
        if watch.worth_telling(&looked, player) {
            tracing::info!(
                "gas station probe: {}; player at {}",
                start_line(&looked),
                place(player)
            );
        }
    }
    let (began, gone) = watch.threads(running);
    for thread in began {
        tracing::info!("gas station probe: thread {thread} runs a gas station");
    }
    for thread in gone {
        tracing::info!("gas station probe: thread {thread} is gone");
    }
    if watch.due(now) {
        let reading = read(image, player);
        if watch.says(reading, now) {
            tracing::info!("gas station probe: {}", reading_line(&reading));
        }
    }
}

/// What came of one start.
fn start_line(looked: &Looked) -> String {
    let found = match looked.found {
        Found::Kind { kind, depth } if kind == GAS_STATION => {
            format!("a gas station ({kind:08X}, {depth} steps in)")
        }
        Found::Kind { kind, depth } => format!("a place of kind {kind:08X} ({depth} steps in)"),
        Found::Several { depth } => format!("a place of more than one kind ({depth} steps in)"),
        Found::Nothing { objects } => format!("a place of no known kind ({objects} objects read)"),
    };
    match looked.thread {
        0 => format!("the game asked for {found}: not started"),
        thread => format!("the game asked for {found}: started, thread {thread}"),
    }
}

fn reading_line(reading: &Reading) -> String {
    let tank = match reading.vehicle {
        Some((vehicle, tank)) => format!(
            "vehicle {vehicle:08X} has {:.2} of {:.2} in its tank",
            tank.level, tank.capacity
        ),
        None => "no vehicle with a tank is near".to_owned(),
    };
    let money = match reading.money {
        Some((cash, bank)) => format!("cash {cash}, bank {bank}"),
        None => "the money was not read".to_owned(),
    };
    format!("{tank}; {money}")
}

/// The tank of the vehicle nearest to the player, and the player's money.
fn read(image: &Image, player: Option<Position>) -> Reading {
    // SAFETY: on the game's main thread, from the frame tick.
    let money = unsafe { romevi_game::money::read(image) }
        .ok()
        .map(|held| (held.cash, held.bank));
    Reading {
        vehicle: player.and_then(|player| nearest_tank(image, player)),
        money,
    }
}

fn nearest_tank(image: &Image, player: Position) -> Option<(u32, Tank)> {
    let (table, _, _) = pools::places(image.base);
    let found = pools::census(image, pools::slot_of(table, VEHICLE), VEHICLE)
        .ok()?
        .found;
    let away = |found: &pools::Found| crate::game::motion::distance(found.position, player);
    let nearest = found
        .iter()
        .filter(|found| away(found) <= NEAR)
        .min_by(|one, other| away(one).total_cmp(&away(other)))?;
    // SAFETY: on the game's main thread; the census just found this vehicle.
    let tank = unsafe { romevi_game::fuel::tank(image, nearest.handle) }?;
    Some((nearest.handle, tank))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Option<Position> = Some([10.0, 20.0, 5.0]);
    const FAR: Option<Position> = Some([10.0 + STRETCH * 2.0, 20.0, 5.0]);

    fn looked(kind: u32, thread: u32) -> Looked {
        Looked {
            found: Found::Kind { kind, depth: 3 },
            thread,
        }
    }

    fn reading(level: f32, cash: i64) -> Reading {
        let tank = Tank {
            capacity: 50.0,
            level,
        };
        Reading {
            vehicle: Some((7, tank)),
            money: Some((cash, 0)),
        }
    }

    #[test]
    fn a_refused_start_is_told_once_in_a_square_and_a_started_one_always() {
        let mut watch = Watch::new();
        const BANK: u32 = 0x3A15_DB98;
        assert!(watch.worth_telling(&looked(BANK, 0), HERE));
        assert!(!watch.worth_telling(&looked(BANK, 0), HERE));
        assert!(watch.worth_telling(&looked(BANK, 0), FAR));
        assert!(watch.worth_telling(&looked(GAS_STATION, 0), HERE));
        assert!(watch.worth_telling(&looked(GAS_STATION, 41), HERE));
        assert!(watch.worth_telling(&looked(GAS_STATION, 42), HERE));
        assert!(start_line(&looked(GAS_STATION, 41)).ends_with("started, thread 41"));
        assert!(start_line(&looked(BANK, 0)).ends_with("not started"));
    }

    #[test]
    fn threads_are_told_as_they_come_and_go() {
        let mut watch = Watch::new();
        assert_eq!(watch.threads(vec![41]), (vec![41], vec![]));
        assert_eq!(watch.threads(vec![41, 42]), (vec![42], vec![]));
        assert_eq!(watch.threads(vec![42]), (vec![], vec![41]));
    }

    #[test]
    fn a_fill_up_and_a_payment_are_told_and_a_running_engine_is_not() {
        let start = Instant::now();
        let mut watch = Watch::new();
        assert!(watch.says(reading(20.0, 100), start));
        assert!(!watch.says(reading(19.9, 100), start), "the engine runs");
        assert!(watch.says(reading(35.0, 100), start), "it is filled");
        assert!(watch.says(reading(35.0, 60), start), "it is paid");
        assert!(!watch.says(reading(35.0, 60), start + TELL_EVERY));
        watch.running = vec![41];
        assert!(watch.says(reading(35.0, 60), start + TELL_EVERY));
        assert!(watch.due(start) && !watch.due(start));
        assert!(watch.due(start + READ_EVERY));
    }
}
