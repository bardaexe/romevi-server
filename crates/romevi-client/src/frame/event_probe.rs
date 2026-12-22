// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The development probe for the game's street events (`romevi_game::event_probe`; nothing unless
//! `ROMEVI_WORLD_PROBE` says `events`): the running event followed from its first frame to its
//! last, in `framework.log`.
//!
//! Every [`LOOK_EVERY`] the peds, vehicles and objects near the player are asked which script
//! owns them (`GET_ENTITY_SCRIPT`), and the event's own are counted, with their middle and the
//! game's population types they have. The wallet is read at the start and at each look; the
//! game's time scale is told whenever it changes.
//!
//! An event its player left behind (farther than [`LEFT_BEHIND`] from where it began for
//! [`LEFT_BEHIND_FOR`]) is told to leave, so the next one can start.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::image::Image;
use romevi_game::map_objects::OBJECT;
use romevi_game::pools::{self, PED, VEHICLE};
use romevi_game::script::{self, Thread};

use crate::game::{Game, entity, native};

use super::probe::{named, place};

/// How often the running event's entities are counted.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// How far from where it began the player may go, in metres, and for how long.
const LEFT_BEHIND: f32 = 400.0;
const LEFT_BEHIND_FOR: Duration = Duration::from_secs(60);
/// How far from the player the event's entities are looked for, in metres, and how many of each
/// kind, nearest first.
const LOOK_WITHIN: f32 = 200.0;
const LOOK_AT_MOST: usize = 128;

/// A place in the world.
type Position = [f32; 3];

/// The event that runs.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Running {
    thread: u32,
    program: u32,
    entry: u64,
    began: Instant,
    /// Where the player stood when it began.
    at: Option<Position>,
    looked: Instant,
    /// Since when the player is far from it.
    far_since: Option<Instant>,
    dismissed: bool,
}

/// What happened to the running event in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Began(Running),
    /// Its entities are to be counted.
    Look(Running),
    /// The player left it behind: it is told to leave.
    LeftBehind(Running),
    Ended(Running, Duration),
}

/// The running event, followed frame by frame.
#[derive(Debug, Default)]
struct Watch {
    running: Option<Running>,
}

impl Watch {
    /// One frame: `threads` are the game's, `player` is where the player stands.
    fn step(&mut self, threads: &[Thread], player: Option<Position>, now: Instant) -> Option<Step> {
        let Some(running) = &mut self.running else {
            let thread = threads
                .iter()
                .find(|thread| romevi_game::event_probe::name(thread.hash).is_some())?;
            let running = Running {
                thread: thread.id,
                program: thread.hash,
                entry: thread.entry,
                began: now,
                at: player,
                looked: now,
                far_since: None,
                dismissed: false,
            };
            self.running = Some(running);
            return Some(Step::Began(running));
        };
        if !threads.iter().any(|thread| thread.id == running.thread) {
            let ended = *running;
            self.running = None;
            let lasted = now.saturating_duration_since(ended.began);
            return Some(Step::Ended(ended, lasted));
        }
        if !running.dismissed && left_behind(running, player, now) {
            running.dismissed = true;
            return Some(Step::LeftBehind(*running));
        }
        if now.saturating_duration_since(running.looked) >= LOOK_EVERY {
            running.looked = now;
            return Some(Step::Look(*running));
        }
        None
    }
}

/// Whether the player has been far from `running` for long enough.
fn left_behind(running: &mut Running, player: Option<Position>, now: Instant) -> bool {
    let far = match (running.at, player) {
        (Some(at), Some(player)) => distance(at, player) > LEFT_BEHIND,
        _ => false,
    };
    if !far {
        running.far_since = None;
        return false;
    }
    let since = *running.far_since.get_or_insert(now);
    now.saturating_duration_since(since) >= LEFT_BEHIND_FOR
}

fn distance(one: Position, other: Position) -> f32 {
    crate::game::motion::distance(one, other)
}

/// The event's entities of one kind.
#[derive(Clone, Debug, Default, PartialEq)]
struct Owned {
    places: Vec<Position>,
    /// How many have each of the game's population types.
    populations: BTreeMap<u8, usize>,
}

impl Owned {
    fn add(&mut self, found: &pools::Found) {
        self.places.push(found.position);
        *self.populations.entry(found.population).or_default() += 1;
    }
}

/// The middle of `places`; none when there are none.
fn middle(places: &[Position]) -> Option<Position> {
    let count = places.len() as f32;
    (!places.is_empty()).then(|| {
        std::array::from_fn(|axis| places.iter().map(|place| place[axis]).sum::<f32>() / count)
    })
}

static WATCH: Mutex<Watch> = Mutex::new(Watch { running: None });
/// The time scale told last.
static TIME_SCALE: Mutex<Option<f32>> = Mutex::new(None);

/// Once a frame.
pub(super) fn watch(game: &Game, now: Instant) {
    if !romevi_game::probe::events() {
        return;
    }
    time_scale(game);
    let image = game.image();
    let player = romevi_game::player::local(image).map(|pose| pose.position);
    let step = match WATCH.lock() {
        Ok(mut watch) => watch.step(&script::threads(image), player, now),
        Err(_) => None,
    };
    match step {
        None => {}
        Some(Step::Began(running)) => tracing::info!(
            "event probe: {} began at entry {:08X}, thread {}; player at {}; {}",
            named(running.program),
            running.entry,
            running.thread,
            place(running.at),
            wallet(image)
        ),
        Some(Step::Look(running)) => look(game, &running, player),
        Some(Step::LeftBehind(running)) => {
            tracing::info!(
                "event probe: {} was left behind; it is asked to leave",
                named(running.program)
            );
            romevi_game::event_probe::dismiss();
        }
        Some(Step::Ended(running, lasted)) => {
            romevi_game::event_probe::ended();
            tracing::info!(
                "event probe: {} is over after {} seconds{}; {}",
                named(running.program),
                lasted.as_secs(),
                if running.dismissed {
                    " (it was asked to leave)"
                } else {
                    ""
                },
                wallet(image)
            );
        }
    }
}

/// The game's time scale, told when it changes.
fn time_scale(game: &Game) {
    let scale = game.float(native!("_GET_SCRIPT_TIME_SCALE"), &[]);
    if let Ok(mut told) = TIME_SCALE.lock()
        && scale.is_some()
        && *told != scale
    {
        *told = scale;
        tracing::info!(
            "event probe: the game's time scale is {}",
            scale.unwrap_or_default()
        );
    }
}

fn wallet(image: &Image) -> String {
    // SAFETY: on the game's main thread, from the frame tick.
    match unsafe { romevi_game::money::read(image) } {
        Ok(held) => format!("cash {}, bank {}", held.cash, held.bank),
        Err(error) => format!("the money was not read: {error}"),
    }
}

/// The running event's entities near the player, counted and told.
fn look(game: &Game, running: &Running, player: Option<Position>) {
    let Some(player) = player else {
        return;
    };
    let mut places = Vec::new();
    let mut parts = Vec::new();
    for (name, kind) in [("peds", PED), ("vehicles", VEHICLE), ("objects", OBJECT)] {
        match owned(game, running.program, kind, player) {
            Ok(owned) => {
                parts.push(format!(
                    "{} {name} (population types {:?})",
                    owned.places.len(),
                    owned.populations
                ));
                places.extend(owned.places);
            }
            Err(error) => parts.push(format!("the {name} were not read ({error})")),
        }
    }
    tracing::info!(
        "event probe: {} owns {}; their middle is {}; {}",
        named(running.program),
        parts.join(", "),
        place(middle(&places)),
        wallet(game.image())
    );
}

/// The entities of `kind` near `player` that `program` owns.
fn owned(game: &Game, program: u32, kind: u8, player: Position) -> Result<Owned, pools::Untrusted> {
    let image = game.image();
    let (table, _, _) = pools::places(image.base);
    let mut near = pools::census(image, pools::slot_of(table, kind), kind)?.found;
    near.retain(|found| distance(found.position, player) <= LOOK_WITHIN);
    near.sort_by(|one, other| {
        distance(one.position, player).total_cmp(&distance(other.position, player))
    });
    let mut owned = Owned::default();
    for found in near.iter().take(LOOK_AT_MOST) {
        // SAFETY: from the frame tick, inside the framework's script scope on the game's main
        // thread; `found` is live (this census found it).
        let value = unsafe { romevi_game::hooks::entity_value(image, found.address, kind) };
        let owner =
            value.and_then(|value| game.int(native!("GET_ENTITY_SCRIPT"), &[entity(value)]));
        if owner.is_some_and(|owner| owner as u32 == program) {
            owned.add(found);
        }
    }
    Ok(owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR_CRASH: u32 = 0x7270_8A7D;
    const STORY: u32 = 0x5B5E_EFFE;
    const HERE: Option<Position> = Some([10.0, 20.0, 5.0]);
    const FAR: Option<Position> = Some([10.0 + LEFT_BEHIND + 1.0, 20.0, 5.0]);

    fn thread(id: u32, hash: u32) -> Thread {
        Thread {
            address: 0,
            kind: script::Kind::Program,
            id,
            hash,
            state: 1,
            priority: 0,
            entry: 7,
            program: 1,
        }
    }

    fn began(watch: &mut Watch, now: Instant) -> Running {
        match watch.step(&[thread(1, STORY), thread(9, CAR_CRASH)], HERE, now) {
            Some(Step::Began(running)) => running,
            other => panic!("it did not begin: {other:?}"),
        }
    }

    #[test]
    fn an_event_is_followed_from_its_start_to_its_end() {
        let start = Instant::now();
        let mut watch = Watch::default();
        assert_eq!(watch.step(&[thread(1, STORY)], HERE, start), None);
        let running = began(&mut watch, start);
        assert_eq!(
            (running.thread, running.program, running.entry),
            (9, CAR_CRASH, 7)
        );
        let threads = [thread(9, CAR_CRASH)];
        assert_eq!(watch.step(&threads, HERE, start + LOOK_EVERY / 2), None);
        assert!(matches!(
            watch.step(&threads, HERE, start + LOOK_EVERY),
            Some(Step::Look(_))
        ));
        assert_eq!(watch.step(&threads, HERE, start + LOOK_EVERY), None);
        let end = watch.step(&[], HERE, start + LOOK_EVERY * 3);
        assert!(matches!(end, Some(Step::Ended(_, lasted)) if lasted == LOOK_EVERY * 3));
        assert_eq!(watch.running, None);
    }

    #[test]
    fn an_event_left_behind_is_told_to_leave_once() {
        let start = Instant::now();
        let mut watch = Watch::default();
        began(&mut watch, start);
        let threads = [thread(9, CAR_CRASH)];
        watch.step(&threads, FAR, start);
        // Back near it: the time far away starts again.
        watch.step(&threads, HERE, start + LEFT_BEHIND_FOR / 2);
        watch.step(&threads, FAR, start + LEFT_BEHIND_FOR);
        assert!(!watch.running.unwrap().dismissed);
        let left = watch.step(&threads, FAR, start + LEFT_BEHIND_FOR * 2);
        assert!(matches!(left, Some(Step::LeftBehind(_))));
        let after = watch.step(&threads, FAR, start + LEFT_BEHIND_FOR * 2);
        assert!(!matches!(after, Some(Step::LeftBehind(_))), "once");
    }

    #[test]
    fn the_middle_of_nothing_is_nowhere() {
        assert_eq!(middle(&[]), None);
        assert_eq!(
            middle(&[[0.0, 0.0, 0.0], [2.0, 4.0, 6.0]]),
            Some([1.0, 2.0, 3.0])
        );
    }
}
