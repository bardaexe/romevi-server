// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A stand-in sits where its player sits (`romevi_session::sit`, the server's `sits`): it is
//! given the game's own scenario task at its player's seat, and while that plays it is neither
//! walked nor put (nothing is frozen; the task holds it on the seat as the game holds its own
//! people on one). Its sit ends gently (`CLEAR_PED_TASKS`, which plays the getting up) when the
//! server says its player no longer sits, or its player is no longer at the seat (moved off,
//! teleported, dead, in a vehicle); one that leaves the view goes with its stand-in.
//!
//! How a sit is started: at the game's own scenario point nearest the seat
//! (`TASK_USE_NEAREST_SCENARIO_TO_COORD_WARP`, so the network never chooses the scenario a ped
//! plays); on a start again, when the seat names its scenario and the game finds a point of that
//! type there (`FIND_SCENARIO_OF_TYPE_HASH`), that scenario at the seat
//! (`TASK_START_SCENARIO_AT_POSITION`). It is read back every [`CHECK_EVERY`]
//! (`IS_PED_USING_ANY_SCENARIO`), started again at most [`RESTARTS`] times, then given up (the
//! stand-in follows its player again) and told once. At most [`STARTS_MAX`] new seats are started
//! in [`STARTS_WINDOW`]. None of these natives has been checked in the game yet; nor has the
//! heading `TASK_START_SCENARIO_AT_POSITION` is given (degrees, as `SET_ENTITY_HEADING` takes it),
//! nor the meaning of its booleans (taken from their names in the natives table).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::sit::Sit;
use romevi_session::{Order, PlayerId, Transform, action};
use serde_json::{Value, json};

use crate::game::motion::vector;
use crate::game::{Game, native};

/// How often a stand-in is asked whether it still plays its sit.
pub(super) const CHECK_EVERY: Duration = Duration::from_secs(2);
/// A sit that does not play is started again this many times, then given up.
pub(super) const RESTARTS: u8 = 3;
/// Metres: a seat that moved less than this is the same seat.
pub(super) const SAME_SEAT: f32 = 0.5;
/// Metres: how far from the seat the game's nearest scenario point may be.
const NEAREST_WITHIN: f32 = 1.0;
/// `TASK_USE_NEAREST_SCENARIO_TO_COORD_WARP`'s time to leave the point: 0, never by itself.
const STAY: i64 = 0;
/// `TASK_START_SCENARIO_AT_POSITION`'s duration: -1, until it is stopped.
const UNTIL_STOPPED: i64 = -1;
/// `TASK_START_SCENARIO_AT_POSITION`'s blend parameter left to the game: -1.
const GAME_BLEND: f32 = -1.0;
/// The most new seats one stand-in starts within [`STARTS_WINDOW`].
pub(super) const STARTS_MAX: u8 = 4;
/// The window [`STARTS_MAX`] counts in.
pub(super) const STARTS_WINDOW: Duration = Duration::from_secs(10);

/// Every player's sit, as the server said.
static SITS: Mutex<BTreeMap<PlayerId, Sit>> = Mutex::new(BTreeMap::new());

/// The server's `sits` orders, from the session's thread.
pub(crate) fn orders(received: &[Order]) {
    let Ok(mut sits) = SITS.lock() else {
        return;
    };
    for order in received {
        let Order::Sits(told) = order else {
            continue;
        };
        for (player, sit) in &told.players {
            let player = PlayerId::new(*player);
            match sit.filter(|sit| sit.check().is_ok()) {
                Some(sit) => sits.insert(player, sit),
                None => sits.remove(&player),
            };
        }
    }
}

/// A seat taken back: the next server says again who sits.
pub(crate) fn clear() {
    if let Ok(mut sits) = SITS.lock() {
        sits.clear();
    }
}

/// `player`'s sit, as the server said.
pub(super) fn of(player: PlayerId) -> Option<Sit> {
    SITS.lock().ok()?.get(&player).copied()
}

/// The sit a stand-in should play: its player's, while their pose is on foot, alive and at it.
pub(super) fn wanted(sit: Option<Sit>, pose: &Transform) -> Option<Sit> {
    let act = pose.action();
    let able = pose.ride().is_none() && !act.has(action::IN_VEHICLE) && !act.has(action::DEAD);
    sit.filter(|sit| able && sit.holds_at(pose.position()))
}

/// How a sit is started.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Start {
    /// At the game's own scenario point nearest the seat.
    Nearest(Sit),
    /// The seat's scenario at the seat, if the game has a point of it there.
    Scenario(Sit),
}

/// What to do to a stand-in this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    Nothing,
    /// Its tasks cleared, then the sit started.
    Start(Start),
    /// The gentle stop.
    Stop,
    /// It plays no sit after all: told once.
    GiveUp(Sit),
}

/// A sit a stand-in plays.
#[derive(Clone, Copy, Debug)]
struct Playing {
    sit: Sit,
    checked: Instant,
    restarts: u8,
    gave_up: bool,
}

/// What a stand-in does about a sit.
#[derive(Debug, Default)]
pub(crate) struct Sitting {
    playing: Option<Playing>,
    /// When the window of new starts began, and how many it holds.
    starts: Option<(Instant, u8)>,
}

fn same(a: &Sit, b: &Sit) -> bool {
    a.scenario == b.scenario && a.distance_to(b.at) <= SAME_SEAT
}

impl Sitting {
    /// Whether the stand-in plays a sit now: it is then neither walked nor put.
    pub(super) fn holds(&self) -> bool {
        self.playing.is_some_and(|playing| !playing.gave_up)
    }

    /// One frame: `want` the sit to play ([`wanted`]), `plays` whether the game says the ped
    /// plays a scenario (asked only when a check is due).
    pub(super) fn step(
        &mut self,
        want: Option<Sit>,
        now: Instant,
        plays: &dyn Fn() -> bool,
    ) -> Step {
        let Some(sit) = want else {
            return match self.playing.take() {
                Some(playing) if !playing.gave_up => Step::Stop,
                _ => Step::Nothing,
            };
        };
        match &mut self.playing {
            Some(playing) if same(&playing.sit, &sit) => check(playing, now, plays),
            _ => self.begin(sit, now),
        }
    }

    /// A new seat started, unless the window is full (then the stand-in follows its player).
    fn begin(&mut self, sit: Sit, now: Instant) -> Step {
        let was_playing = self.holds();
        let (since, count) = self
            .starts
            .filter(|(since, _)| now.saturating_duration_since(*since) < STARTS_WINDOW)
            .unwrap_or((now, 0));
        if count >= STARTS_MAX {
            self.playing = None;
            return if was_playing {
                Step::Stop
            } else {
                Step::Nothing
            };
        }
        self.starts = Some((since, count + 1));
        self.playing = Some(Playing {
            sit,
            checked: now,
            restarts: 0,
            gave_up: false,
        });
        Step::Start(Start::Nearest(sit))
    }
}

/// A sit that plays, checked when it is due: started again when it does not, given up after
/// [`RESTARTS`].
fn check(playing: &mut Playing, now: Instant, plays: &dyn Fn() -> bool) -> Step {
    if playing.gave_up || now.saturating_duration_since(playing.checked) < CHECK_EVERY {
        return Step::Nothing;
    }
    playing.checked = now;
    if plays() {
        playing.restarts = 0;
        return Step::Nothing;
    }
    if playing.restarts >= RESTARTS {
        playing.gave_up = true;
        return Step::GiveUp(playing.sit);
    }
    playing.restarts += 1;
    let sit = playing.sit;
    // Every other start again tries the seat's own scenario, when it names one.
    let scenario = sit.scenario != 0 && playing.restarts % 2 == 1;
    Step::Start(if scenario {
        Start::Scenario(sit)
    } else {
        Start::Nearest(sit)
    })
}

/// Once a frame for a live stand-in on foot (`ped`, its player `player` at `pose`): its sit
/// played or stopped. Whether it sits, so it is neither walked nor put.
pub(super) fn sit(
    game: &Game,
    sitting: &mut Sitting,
    (player, ped): (PlayerId, &Value),
    pose: &Transform,
    now: Instant,
) -> bool {
    let want = wanted(of(player), pose);
    if want.is_none() && sitting.playing.is_none() {
        return false;
    }
    let plays = || {
        game.bool(
            native!("IS_PED_USING_ANY_SCENARIO"),
            &[ped.clone(), json!(false)],
        )
    };
    match sitting.step(want, now, &plays) {
        Step::Nothing => {}
        Step::Stop => stop(game, ped),
        Step::Start(how) => {
            stop(game, ped);
            start(game, ped, how);
        }
        Step::GiveUp(sit) => tracing::warn!(
            "stand-in of player {}: its sit (scenario {:08X}) did not play after {RESTARTS} \
             starts; it follows its player instead",
            player.get(),
            sit.scenario
        ),
    }
    sitting.holds()
}

/// The gentle stop: a scenario's getting up plays.
fn stop(game: &Game, ped: &Value) {
    game.run(
        native!("CLEAR_PED_TASKS"),
        &[ped.clone(), json!(false), json!(false)],
    );
}

fn start(game: &Game, ped: &Value, how: Start) {
    let sit = match how {
        Start::Scenario(sit) if has_point(game, &sit) => {
            game.run(
                native!("TASK_START_SCENARIO_AT_POSITION"),
                &[
                    ped.clone(),
                    json!(sit.scenario),
                    vector(sit.at),
                    json!(sit.heading),
                    json!(UNTIL_STOPPED),
                    json!(true),
                    json!(true),
                    json!(0),
                    json!(GAME_BLEND),
                    json!(false),
                ],
            );
            return;
        }
        Start::Scenario(sit) | Start::Nearest(sit) => sit,
    };
    game.run(
        native!("TASK_USE_NEAREST_SCENARIO_TO_COORD_WARP"),
        &[
            ped.clone(),
            vector(sit.at),
            json!(NEAREST_WITHIN),
            json!(STAY),
            json!(false),
            json!(false),
            json!(false),
            json!(false),
        ],
    );
}

/// Whether the game has a scenario point of the seat's type at the seat: only then is a type
/// that came over the network given to a task.
fn has_point(game: &Game, sit: &Sit) -> bool {
    game.call(
        native!("FIND_SCENARIO_OF_TYPE_HASH"),
        &[
            vector(sit.at),
            json!(sit.scenario),
            json!(NEAREST_WITHIN),
            json!(false),
            json!(false),
        ],
    )
    .and_then(|results| results.into_iter().next())
    .is_some_and(|point| !point.is_null() && point != json!(0))
}
