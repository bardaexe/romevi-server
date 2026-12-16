// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What exists in this game, as the server's owner set it (`romevi:features`,
//! [`romevi_session::features`]): the map, the places, the game's activities and street events.
//!
//! - **The map.** `map_revealed` opens the whole map once free roam has begun:
//!   - the fog of war (the pause map's and the radar's, fog [`FOG_ID`], the one the game's
//!     scripts use) is revealed by a pass over a grid of the world ([`grid`]): each point that
//!     is still fogged is revealed (`SET_MINIMAP_FOW_REVEAL_COORDINATE`), a region at a time, a
//!     slice of points a frame. The pass runs once a session, and again when the setting turns
//!     on; nothing in free roam fogs the map again. Turned off, the fog of war is reset
//!     (`RESET_MINIMAP_FOW`): the map is fogged again, the places already visited included;
//!   - the radar's own flag (`SET_MINIMAP_HIDE_FOW`) is set beside it, again every few seconds
//!     since the game's scripts set it too, and given back once when the setting turns off.
//!
//!   Marking every location discovered waits for the location registry's natives to be proven.
//! - **The idle entry.** With `map_idle_entry` off the game's "Explore Leonida" entry is never
//!   built ([`romevi_game::map`]): one byte of the story's map library, changed once the library
//!   is loaded, only when its bytes are exactly the game's, and put back when the setting is
//!   turned on. Checked every second, so a library the game loads again is changed again.
//! - **The story's holds.** The game's story holds whole categories of places (cash machines,
//!   shops, property, ...) until its missions release them, which never happens in free roam
//!   ([`romevi_game::holds`]). Every few seconds the holds are read and logged when they change,
//!   and each is released in the holding script's own scope (a release only removes the caller's
//!   hold), unless its category's switch is off ([`decide`]). This runs from the frame driver,
//!   outside the framework's own scope ([`holds`]).
//! - **The places, activities and street events** are logged as they arrive; each place type
//!   takes effect when it is released.
//!
//! An older server sends no features: then nothing here changes the game.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::holds::Holder;
use romevi_game::image::Image;
use romevi_game::map::{Applied, Patch};
use romevi_game::script;
use romevi_session::features::Features;
use serde_json::{Value, json};

use crate::natives::Game;

/// How often the idle entry's byte is checked, and the radar's flag set again while revealed.
const CHECK_EVERY: Duration = Duration::from_secs(1);
const FOG_EVERY: Duration = Duration::from_secs(5);
/// How often the story's holds are read (and released again).
const HOLDS_EVERY: Duration = Duration::from_secs(5);

/// The fog of war the game's scripts reveal, test and reset: the one id they all use.
const FOG_ID: u32 = 0x3654_8962;

/// The fog natives, by name.
const SHOULD_UPDATE: &str = "_SET_MINIMAP_FOW_SHOULD_UPDATE";
const IS_REVEALED: &str = "_IS_LOCATION_REVEALED_IN_FOW_AREA";
const REVEAL: &str = "SET_MINIMAP_FOW_REVEAL_COORDINATE";
const RESET: &str = "RESET_MINIMAP_FOW";
/// The native that holds and releases a category of places.
const HOLD: &str = "_SET_HELD_LOCATION_CATEGORY";

/// The grid the fog pass walks, in world metres. The game's scripts reveal and test points from
/// x -9700 to 2800 and y -8300 to 9000; the grid reaches well past them on every side. A point
/// outside every region of the fog reads as revealed and costs one call. The fog is kept by
/// region, not by small tile, so one point in a region opens all of it: if patches of fog are
/// left, halve [`STEP`](grid::STEP).
mod grid {
    pub const X_FROM: i32 = -12_000;
    pub const X_TO: i32 = 6_000;
    pub const Y_FROM: i32 = -11_000;
    pub const Y_TO: i32 = 12_000;
    pub const STEP: i32 = 150;
    /// Points tested a frame, so no frame is long.
    pub const PER_FRAME: usize = 150;

    pub fn columns() -> usize {
        ((X_TO - X_FROM) / STEP) as usize + 1
    }

    pub fn rows() -> usize {
        ((Y_TO - Y_FROM) / STEP) as usize + 1
    }

    /// The points of the grid.
    pub fn points() -> usize {
        columns() * rows()
    }

    /// Point `index` (row by row), none past the last.
    pub fn point(index: usize) -> Option<(f32, f32)> {
        if index >= points() {
            return None;
        }
        let column = (index % columns()) as i32;
        let row = (index / columns()) as i32;
        Some((
            (X_FROM + column * STEP) as f32,
            (Y_FROM + row * STEP) as f32,
        ))
    }
}

/// Where the fog pass is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reveal {
    /// Not run yet this session (or the setting turned off): free roam with `map_revealed` on
    /// starts it.
    Due,
    /// Walking the grid.
    Walking(Walk),
    /// Walked this session: nothing until a new session or the setting turns on again.
    Walked,
    /// A fog native failed: nothing more this session.
    Stopped,
}

/// A pass over the grid so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Walk {
    /// The next point.
    next: usize,
    /// Points tested.
    checked: u32,
    /// Points found fogged and revealed: each opens one region.
    opened: u32,
    /// Of those, points that still read as fogged right after their reveal.
    stayed: u32,
}

/// What the fog pass does this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Nothing,
    Start,
    Continue,
    /// The setting turned off after this game opened the fog: fog it again, once.
    Reset,
}

/// What the fog pass does, from where it is, whether this game opened the fog and the setting.
fn reveal_step(reveal: Reveal, opened: bool, revealed: bool) -> Step {
    match (revealed, reveal) {
        (true, Reveal::Due) => Step::Start,
        (true, Reveal::Walking(_)) => Step::Continue,
        (true, Reveal::Walked | Reveal::Stopped) => Step::Nothing,
        (false, _) if opened => Step::Reset,
        (false, _) => Step::Nothing,
    }
}

/// How a slice of the pass ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Progress {
    /// Points are left for the next frame.
    More,
    /// The last point is done.
    Finished,
    /// This native failed: the pass stops.
    Failed(&'static str),
}

/// Walk at most `budget` points of the grid: test each (`is_revealed`; none when the native
/// failed) and reveal the ones fogged (`open`; whether it ran), testing them again after.
fn walk(
    walk: &mut Walk,
    budget: usize,
    mut is_revealed: impl FnMut(f32, f32) -> Option<bool>,
    mut open: impl FnMut(f32, f32) -> bool,
) -> Progress {
    for _ in 0..budget {
        let Some((x, y)) = grid::point(walk.next) else {
            return Progress::Finished;
        };
        let Some(revealed) = is_revealed(x, y) else {
            return Progress::Failed(IS_REVEALED);
        };
        walk.checked += 1;
        if !revealed {
            if !open(x, y) {
                return Progress::Failed(REVEAL);
            }
            walk.opened += 1;
            match is_revealed(x, y) {
                Some(true) => {}
                Some(false) => walk.stayed += 1,
                None => return Progress::Failed(IS_REVEALED),
            }
        }
        walk.next += 1;
    }
    if grid::point(walk.next).is_some() {
        Progress::More
    } else {
        Progress::Finished
    }
}

/// The line for a finished pass, and whether it is a warning. `first`: the first pass of this
/// game, when the map has its saved fog.
fn revealed_line(walk: &Walk, first: bool) -> (String, bool) {
    let mut line = format!(
        "map: fog of war revealed ({} regions opened, {} points checked)",
        walk.opened, walk.checked
    );
    let mut warn = false;
    if walk.stayed > 0 {
        warn = true;
        line.push_str(&format!(
            "; {} of those points still read as fogged right after {REVEAL}: the reveal does not \
             open the fog as expected",
            walk.stayed
        ));
    }
    if walk.opened == 0 && first {
        warn = true;
        line.push_str(&format!(
            "; nothing read as fogged: if the pause map still shows fog, {IS_REVEALED} does not \
             read the fog as expected"
        ));
    }
    (line, warn)
}

/// What this game last did.
struct Done {
    /// The radar's flag as last set: `Some(hidden)`.
    fog: Option<bool>,
    fog_at: Option<Instant>,
    checked_at: Option<Instant>,
    /// What the last idle-entry check found, to log only changes.
    entry: Option<Applied>,
    /// The fog pass.
    reveal: Reveal,
    /// A fog pass started since the fog was last reset: turning the setting off resets it.
    opened: bool,
    /// Fog passes started in this game.
    passes: u32,
}

static DONE: Mutex<Done> = Mutex::new(Done {
    fog: None,
    fog_at: None,
    checked_at: None,
    entry: None,
    reveal: Reveal::Due,
    opened: false,
    passes: 0,
});

/// From the session thread, after a synchronisation: say what changed.
pub(crate) fn received(before: Option<&Features>, now: Option<&Features>) {
    let Some(now) = now else {
        return;
    };
    if before.is_some_and(|before| before.same_settings(now)) {
        return;
    }
    tracing::info!("{}", describe(now));
}

/// One line for the log: every switch the server sent.
fn describe(features: &Features) -> String {
    let on_off = |on: bool| if on { "on" } else { "off" };
    let list = |on: bool| {
        let names: Vec<&str> = features
            .places
            .iter()
            .filter(|(_, value)| **value == on)
            .map(|(name, _)| name.as_str())
            .collect();
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    format!(
        "the server's features: map_revealed {}, map_idle_entry {}, activities {}, world_events {}; places on: {}; places off: {}",
        on_off(features.map_revealed),
        on_off(features.map_idle_entry),
        on_off(features.activities),
        on_off(features.world_events),
        list(true),
        list(false),
    )
}

/// The idle entry's state the server wants.
fn wanted_entry(features: &Features) -> Patch {
    if features.map_idle_entry {
        Patch::Game
    } else {
        Patch::Removed
    }
}

/// Whether the radar's flag is set this frame, and to what: on a change, and again every
/// [`FOG_EVERY`] while the map is revealed.
fn fog_due(done: &Done, revealed: bool, now: Instant) -> Option<bool> {
    match done.fog {
        Some(hidden) if hidden != revealed => Some(revealed),
        None if revealed => Some(true),
        // Not revealed and never touched: the game's own fog, left alone.
        None => None,
        Some(true) => done
            .fog_at
            .is_none_or(|at| now.saturating_duration_since(at) >= FOG_EVERY)
            .then_some(true),
        Some(false) => None,
    }
}

/// One line for a check of the idle entry, when it differs from the last.
fn entry_line(applied: Applied) -> String {
    match applied {
        Applied::Already(Patch::Removed) | Applied::Changed(Patch::Removed) => {
            "map: the game's \"Explore Leonida\" entry is removed (map_idle_entry off)".to_owned()
        }
        Applied::Already(_) | Applied::Changed(_) => {
            "map: the game's \"Explore Leonida\" entry is the game's own (map_idle_entry on)"
                .to_owned()
        }
        Applied::Missing(missing) => {
            format!("map: the idle entry waits: {missing}")
        }
        Applied::Unexpected(bytes) => format!(
            "map: the idle entry is NOT changed: the map library's bytes are not the expected ones ({})",
            bytes.iter().map(|b| format!("{b:02X}")).collect::<String>()
        ),
        Applied::ReadOnly => {
            "map: the idle entry is NOT changed: the map library's code cannot be written"
                .to_owned()
        }
    }
}

/// Once a frame, from the features' tick. `free_roam`: the story is ended and the player is in
/// the server's world.
pub(crate) fn tick(game: &Game, free_roam: bool) {
    let Some(features) = romevi_session::features::current() else {
        return;
    };
    let Ok(mut done) = DONE.lock() else {
        return;
    };
    let now = Instant::now();
    if done
        .checked_at
        .is_none_or(|at| now.saturating_duration_since(at) >= CHECK_EVERY)
    {
        done.checked_at = Some(now);
        // SAFETY: from the features' tick, on the game's main thread, where its scripts run.
        let applied = unsafe { romevi_game::map::apply(game.image(), wanted_entry(&features)) };
        let seen = match applied {
            // Changed or already so: the same news.
            Applied::Changed(patch) => Applied::Already(patch),
            other => other,
        };
        if done.entry != Some(seen) {
            let line = entry_line(applied);
            match applied {
                Applied::Unexpected(_) | Applied::ReadOnly => tracing::warn!("{line}"),
                _ => tracing::info!("{line}"),
            }
            done.entry = Some(seen);
        }
    }
    if !free_roam {
        return;
    }
    if let Some(hidden) = fog_due(&done, features.map_revealed, now) {
        if game.run("SET_MINIMAP_HIDE_FOW", &[json!(hidden)]) {
            if done.fog != Some(hidden) {
                tracing::info!(
                    "map: radar fog flag {} (map_revealed {})",
                    if hidden { "set" } else { "given back" },
                    if hidden { "on" } else { "off" }
                );
            }
            done.fog = Some(hidden);
        } else if done.fog != Some(hidden) {
            tracing::warn!("map: SET_MINIMAP_HIDE_FOW was not run; tried again");
        }
        done.fog_at = Some(now);
    }
    fog_of_war(game, &mut done, features.map_revealed);
}

/// The fog of war's pass this frame: start, go on, or reset it.
fn fog_of_war(game: &Game, done: &mut Done, revealed: bool) {
    match reveal_step(done.reveal, done.opened, revealed) {
        Step::Nothing => return,
        Step::Reset => {
            done.reveal = Reveal::Due;
            done.opened = false;
            tracing::info!("map: resetting the fog of war {FOG_ID:08X} (map_revealed off)");
            if game.run(RESET, &[json!(FOG_ID)]) {
                tracing::info!(
                    "map: fog of war reset (map_revealed off): the map is fogged again, places \
                     already visited included"
                );
            } else {
                tracing::warn!(
                    "map: {RESET} was not run: the map stays uncovered until the game restarts"
                );
            }
            return;
        }
        Step::Start => {
            done.passes += 1;
            done.opened = true;
            tracing::info!(
                "map: revealing the fog of war {FOG_ID:08X} (map_revealed on): {} points, x {} to \
                 {}, y {} to {}, every {} m, {} a frame",
                grid::points(),
                grid::X_FROM,
                grid::X_TO,
                grid::Y_FROM,
                grid::Y_TO,
                grid::STEP,
                grid::PER_FRAME
            );
            // A script ended half-way may have left the fog's updates off.
            if !game.run(SHOULD_UPDATE, &[json!(true), json!(FOG_ID)]) {
                tracing::warn!(
                    "map: {SHOULD_UPDATE} was not run: the fog of war is not revealed this session"
                );
                done.reveal = Reveal::Stopped;
                return;
            }
            done.reveal = Reveal::Walking(Walk::default());
        }
        Step::Continue => {}
    }
    let Reveal::Walking(mut state) = done.reveal else {
        return;
    };
    let at = |x: f32, y: f32| json!({"x": x, "y": y, "z": 0.0});
    let progress = walk(
        &mut state,
        grid::PER_FRAME,
        |x, y| {
            game.call(IS_REVEALED, &[at(x, y), json!(FOG_ID)])?
                .first()
                .and_then(Value::as_bool)
        },
        |x, y| game.run(REVEAL, &[at(x, y), json!(FOG_ID)]),
    );
    match progress {
        Progress::More => done.reveal = Reveal::Walking(state),
        Progress::Finished => {
            done.reveal = Reveal::Walked;
            let (line, warn) = revealed_line(&state, done.passes == 1);
            if warn {
                tracing::warn!("{line}");
            } else {
                tracing::info!("{line}");
            }
        }
        Progress::Failed(native) => {
            done.reveal = Reveal::Stopped;
            tracing::warn!(
                "map: the fog of war pass stopped at point {} of {}: {native} failed (the line \
                 above says why); {} regions opened, {} points checked so far",
                state.next + 1,
                grid::points(),
                state.opened,
                state.checked
            );
        }
    }
}

/// Place categories the game's scripts hold, by hash.
const ATMS: u32 = 0x1C7A_8485;
const SHOPS: u32 = 0x3BCF_3E4C;
const REAL_ESTATE: u32 = 0x8A6A_62BF;
/// The categories whose names are known, for the log.
const NAMED: [(u32, &str); 6] = [
    (ATMS, "atms"),
    (SHOPS, "shops"),
    (0x9E20_C73C, "collectibles"),
    (0x84ED_18E1, "stunts"),
    (0x602F_31AB, "basketball"),
    (REAL_ESTATE, "realestate"),
];
/// The place switches that are shops: the game's one shop category is released when any is on.
const SHOP_TYPES: [&str; 9] = [
    "gun_shops",
    "clothing_shops",
    "barbers",
    "tattoo_shops",
    "pawn_shops",
    "jewelry_stores",
    "convenience_stores",
    "liquor_stores",
    "mod_shops",
];

/// A category for the log: its name where known, and its hash.
fn category(hash: u32) -> String {
    match NAMED.iter().find(|(known, _)| *known == hash) {
        Some((_, name)) => format!("{name} ({hash:08X})"),
        None => format!("{hash:08X}"),
    }
}

/// What is done with a category the story holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Release,
    /// Left as the story has it: the switch that is off.
    Keep(&'static str),
}

/// Release every category the story holds, except one whose switch is off.
fn decide(category: u32, features: &Features) -> Decision {
    let switch = |on: bool, off: &'static str| {
        if on {
            Decision::Release
        } else {
            Decision::Keep(off)
        }
    };
    match category {
        ATMS => switch(features.place("atms"), "atms off"),
        REAL_ESTATE => switch(features.place("real_estate"), "real_estate off"),
        SHOPS => switch(
            SHOP_TYPES.iter().any(|name| features.place(name)),
            "every shop switch off",
        ),
        _ => Decision::Release,
    }
}

/// What a read of the holds found.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Found {
    /// Every hold, sorted.
    holders: Vec<Holder>,
    /// The held categories, sorted.
    held: Vec<u32>,
}

/// One holder as the log names it: the thread's script, or that it is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holding {
    /// The thread runs this script (its hash).
    Alive(u32),
    Gone,
}

/// The line for what was found, with each hold's thread and what is done with it.
fn held_line(
    found: &Found,
    holding: impl Fn(&Holder) -> Holding,
    decide: impl Fn(u32) -> Decision,
) -> String {
    if found.holders.is_empty() && found.held.is_empty() {
        return "places: nothing held".to_owned();
    }
    let holds: Vec<String> = found
        .holders
        .iter()
        .map(|holder| {
            let thread = match holding(holder) {
                Holding::Alive(hash) => format!("{hash:08X}"),
                Holding::Gone => "gone".to_owned(),
            };
            let kept = match decide(holder.category) {
                Decision::Release => String::new(),
                Decision::Keep(why) => format!(", kept: {why}"),
            };
            format!(
                "{} by thread {} ({thread}{kept})",
                category(holder.category),
                holder.thread
            )
        })
        .collect();
    let mut line = format!(
        "places: held by the story: {}",
        if holds.is_empty() {
            "no holder".to_owned()
        } else {
            holds.join(", ")
        }
    );
    let unheld: Vec<String> = found
        .held
        .iter()
        .filter(|held| !found.holders.iter().any(|h| h.category == **held))
        .map(|held| category(*held))
        .collect();
    if !unheld.is_empty() {
        line.push_str(&format!(
            "; held with no holder entry: {}",
            unheld.join(", ")
        ));
    }
    line
}

/// The holds' check.
struct Holds {
    checked_at: Option<Instant>,
    /// What the last check found before releasing, to log only changes.
    seen: Option<Found>,
    /// What the last release left held, to log only changes.
    left: Option<Vec<u32>>,
    /// The lists did not read as this build's, and that was logged.
    unreadable: bool,
    /// A release failed: nothing more this session.
    stopped: bool,
}

static HOLDS: Mutex<Holds> = Mutex::new(Holds {
    checked_at: None,
    seen: None,
    left: None,
    unreadable: false,
    stopped: false,
});

/// Read the story's holds and release them, every [`HOLDS_EVERY`] once free roam has begun.
///
/// A release only removes the calling thread's own hold, so each is made inside the holder's
/// scope. That scope is entered from here, the frame driver, the way the framework enters its
/// own: never nested inside the framework's scope.
///
/// # Safety
/// From the frame driver, on the thread that runs the game's scripts this frame, after the
/// framework's script thread started and outside its scope.
pub(crate) unsafe fn holds(image: &Image) {
    let Some(features) = romevi_session::features::current() else {
        return;
    };
    if !crate::features::session().is_some_and(crate::session::Session::in_world) {
        return;
    }
    let Ok(mut state) = HOLDS.lock() else {
        return;
    };
    let now = Instant::now();
    if state.stopped
        || state
            .checked_at
            .is_some_and(|at| now.saturating_duration_since(at) < HOLDS_EVERY)
    {
        return;
    }
    state.checked_at = Some(now);
    let (Some(mut holders), Some(mut held)) = (
        romevi_game::holds::holders(image),
        romevi_game::holds::held(image),
    ) else {
        if !state.unreadable {
            state.unreadable = true;
            tracing::warn!(
                "places: the held place categories cannot be read in this game build; nothing \
                 is released ({})",
                romevi_game::holds::report(image)
            );
        }
        return;
    };
    state.unreadable = false;
    holders.sort_unstable();
    holders.dedup();
    held.sort_unstable();
    let found = Found { holders, held };
    // SAFETY (lookups and scopes below): the caller's promise; each thread is looked up right
    // before its scope is entered.
    let lookup = |id: u32| unsafe { script::lookup(image, id) };
    let changed = state.seen.as_ref() != Some(&found);
    if changed {
        let line = held_line(
            &found,
            |holder| match lookup(holder.thread) {
                Some(thread) => Holding::Alive(thread.hash),
                None => Holding::Gone,
            },
            |category| decide(category, &features),
        );
        tracing::info!("{line}");
        for holder in &found.holders {
            if lookup(holder.thread).is_none() {
                tracing::warn!(
                    "places: {} is held by thread {}, which no longer runs; left as it is",
                    category(holder.category),
                    holder.thread
                );
            }
        }
        state.seen = Some(found.clone());
    }
    let wanted: Vec<&Holder> = found
        .holders
        .iter()
        .filter(|holder| decide(holder.category, &features) == Decision::Release)
        .collect();
    if wanted.is_empty() {
        return;
    }
    if changed {
        tracing::info!(
            "places: releasing {} holds, each in its holder's scope ({HOLD}(category, false))",
            wanted.len()
        );
    }
    let mut released: Vec<u32> = Vec::new();
    for holder in wanted {
        let Some(thread) = lookup(holder.thread) else {
            continue;
        };
        let outcome = unsafe {
            script::within(image, &thread, || {
                crate::natives::run(image, HOLD, &[json!(holder.category), json!(false)])
            })
        };
        match outcome {
            Ok(Ok(_)) => released.push(holder.category),
            Ok(Err(why)) => {
                tracing::warn!(
                    "places: {HOLD} did not release {} for thread {}: {why}; releasing stops for \
                     this session",
                    category(holder.category),
                    holder.thread
                );
                state.stopped = true;
                break;
            }
            Err(error) => {
                tracing::error!(
                    "places: thread {}'s scope could not be entered to release {}: {error}; \
                     releasing stops for this session",
                    holder.thread,
                    category(holder.category)
                );
                state.stopped = true;
                break;
            }
        }
    }
    released.sort_unstable();
    released.dedup();
    if released.is_empty() {
        return;
    }
    if changed {
        tracing::info!(
            "places: released {} categories the story held: {}",
            released.len(),
            released
                .iter()
                .map(|hash| category(*hash))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    // What is still held now: a released category still there did not take.
    let mut left = romevi_game::holds::held(image).unwrap_or_default();
    left.sort_unstable();
    if state.left.as_ref() != Some(&left) {
        let stuck: Vec<String> = released
            .iter()
            .filter(|hash| left.contains(hash))
            .map(|hash| category(*hash))
            .collect();
        let now_held = if left.is_empty() {
            "nothing".to_owned()
        } else {
            left.iter()
                .map(|hash| category(*hash))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if stuck.is_empty() {
            tracing::info!("places: held after the release: {now_held}");
        } else {
            tracing::warn!(
                "places: held after the release: {now_held}; still held although released: {} \
                 (another thread holds it, or the release does not work as expected)",
                stuck.join(", ")
            );
        }
        state.left = Some(left);
    }
}

/// The session ended: the next server says again what it wants. What was done stays until it
/// does (a reconnect to the same server sends the same); the fog pass runs again in the next
/// session, and the holds are logged again.
pub(crate) fn clear() {
    if let Ok(mut done) = DONE.lock() {
        done.checked_at = None;
        done.entry = None;
        done.reveal = Reveal::Due;
    }
    if let Ok(mut holds) = HOLDS.lock() {
        holds.checked_at = None;
        holds.seen = None;
        holds.left = None;
        holds.unreadable = false;
        holds.stopped = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn features(revealed: bool, idle: bool) -> Features {
        Features::parse(&json!({
            "schema": 1, "revision": 1, "mapRevealed": revealed, "mapIdleEntry": idle,
            "places": {"gun_shops": true, "real_estate": false, "banks": true}
        }))
        .unwrap()
    }

    fn done(fog: Option<bool>, fog_at: Option<Instant>) -> Done {
        Done {
            fog,
            fog_at,
            checked_at: None,
            entry: None,
            reveal: Reveal::Due,
            opened: false,
            passes: 0,
        }
    }

    #[test]
    fn the_fog_is_set_on_a_change_and_kept_while_revealed() {
        let now = Instant::now();
        // Never touched: revealed hides it; not revealed leaves the game's own.
        assert_eq!(fog_due(&done(None, None), true, now), Some(true));
        assert_eq!(fog_due(&done(None, None), false, now), None);
        // Hidden: set again only every few seconds.
        let hidden = done(Some(true), Some(now));
        assert_eq!(fog_due(&hidden, true, now + Duration::from_secs(1)), None);
        assert_eq!(fog_due(&hidden, true, now + FOG_EVERY), Some(true));
        // Turned off: given back once, then left alone.
        assert_eq!(fog_due(&hidden, false, now), Some(false));
        let back = done(Some(false), Some(now));
        assert_eq!(fog_due(&back, false, now + FOG_EVERY * 10), None);
        // Turned on again.
        assert_eq!(fog_due(&back, true, now), Some(true));
    }

    #[test]
    fn the_grid_covers_the_world_in_bounds() {
        assert_eq!(grid::columns(), 121);
        assert_eq!(grid::rows(), 154);
        assert_eq!(grid::points(), 121 * 154);
        assert_eq!(grid::point(0), Some((-12_000.0, -11_000.0)));
        assert_eq!(grid::point(1), Some((-11_850.0, -11_000.0)));
        assert_eq!(grid::point(grid::columns()), Some((-12_000.0, -10_850.0)));
        assert_eq!(grid::point(grid::points()), None);
        let (mut low_x, mut high_x, mut low_y, mut high_y) =
            (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for index in 0..grid::points() {
            let (x, y) = grid::point(index).unwrap();
            low_x = low_x.min(x);
            high_x = high_x.max(x);
            low_y = low_y.min(y);
            high_y = high_y.max(y);
        }
        // Within the bounds, and past the points the game's own scripts use on every side.
        assert!(low_x >= grid::X_FROM as f32 && high_x <= grid::X_TO as f32);
        assert!(low_y >= grid::Y_FROM as f32 && high_y <= grid::Y_TO as f32);
        assert!(low_x < -9_700.0 && high_x > 2_800.0 && low_y < -8_300.0 && high_y > 9_000.0);
        // A pass takes some two seconds of frames, not one long frame.
        assert!(grid::points().div_ceil(grid::PER_FRAME) > 60);
    }

    #[test]
    fn the_pass_starts_once_and_restarts_on_a_setting_change() {
        // Free roam with the map revealed: starts, goes on, then nothing more.
        assert_eq!(reveal_step(Reveal::Due, false, true), Step::Start);
        let walking = Reveal::Walking(Walk::default());
        assert_eq!(reveal_step(walking, true, true), Step::Continue);
        assert_eq!(reveal_step(Reveal::Walked, true, true), Step::Nothing);
        assert_eq!(reveal_step(Reveal::Stopped, true, true), Step::Nothing);
        // Turned off after this game opened the fog: reset once (the pass is due again then and
        // nothing is opened), also half-way through a pass.
        assert_eq!(reveal_step(Reveal::Walked, true, false), Step::Reset);
        assert_eq!(reveal_step(walking, true, false), Step::Reset);
        assert_eq!(reveal_step(Reveal::Due, false, false), Step::Nothing);
        // Never revealed by this game: the game's own fog, left alone.
        assert_eq!(reveal_step(Reveal::Stopped, false, false), Step::Nothing);
        // Turned on again: due again, so it starts.
        assert_eq!(reveal_step(Reveal::Due, false, true), Step::Start);
    }

    #[test]
    fn the_pass_resumes_across_frames_and_opens_only_what_is_fogged() {
        // Fogged west of x = 0; a reveal opens the point.
        let opened = std::cell::RefCell::new(Vec::<(f32, f32)>::new());
        let is_revealed = |x: f32, y: f32| Some(x >= 0.0 || opened.borrow().contains(&(x, y)));
        let open = |x: f32, y: f32| {
            opened.borrow_mut().push((x, y));
            true
        };
        let mut state = Walk::default();
        assert_eq!(walk(&mut state, 10, is_revealed, open), Progress::More);
        assert_eq!((state.next, state.checked, state.opened), (10, 10, 10));
        let mut frames = 1;
        while walk(&mut state, grid::PER_FRAME, is_revealed, open) == Progress::More {
            frames += 1;
        }
        assert!(frames > 60);
        assert_eq!(state.next, grid::points());
        assert_eq!(state.checked as usize, grid::points());
        let west = (0..grid::points())
            .filter(|&i| grid::point(i).unwrap().0 < 0.0)
            .count();
        assert_eq!(state.opened as usize, west);
        assert_eq!(state.stayed, 0);
        // Done: another slice does nothing.
        assert_eq!(
            walk(&mut state, 10, |_, _| unreachable!(), |_, _| unreachable!()),
            Progress::Finished
        );
    }

    #[test]
    fn a_failing_native_stops_the_pass_and_a_reveal_that_does_not_take_is_counted() {
        let mut state = Walk::default();
        assert_eq!(
            walk(&mut state, 10, |_, _| None, |_, _| true),
            Progress::Failed(IS_REVEALED)
        );
        assert_eq!(state.next, 0);
        let mut state = Walk::default();
        assert_eq!(
            walk(&mut state, 10, |_, _| Some(false), |_, _| false),
            Progress::Failed(REVEAL)
        );
        // The reveal runs but the point stays fogged.
        let mut state = Walk::default();
        assert_eq!(
            walk(&mut state, 5, |_, _| Some(false), |_, _| true),
            Progress::More
        );
        assert_eq!((state.opened, state.stayed), (5, 5));
        let (line, warn) = revealed_line(&state, false);
        assert!(warn && line.contains("5 regions opened") && line.contains("still read as fogged"));
        // Nothing fogged on the first pass: a warning; on a later pass, news.
        let none = Walk {
            next: 10,
            checked: 10,
            opened: 0,
            stayed: 0,
        };
        let (line, warn) = revealed_line(&none, true);
        assert!(warn && line.starts_with("map: fog of war revealed (0 regions opened, 10 points"));
        assert!(!revealed_line(&none, false).1);
        let good = Walk { opened: 40, ..none };
        assert_eq!(
            revealed_line(&good, true),
            (
                "map: fog of war revealed (40 regions opened, 10 points checked)".to_owned(),
                false
            )
        );
    }

    fn places(on: &[&str]) -> Features {
        let places: serde_json::Map<String, Value> = on
            .iter()
            .map(|name| ((*name).to_owned(), json!(true)))
            .collect();
        Features::parse(&json!({
            "schema": 1, "revision": 1, "mapRevealed": true, "mapIdleEntry": false,
            "places": places
        }))
        .unwrap()
    }

    #[test]
    fn each_category_is_released_unless_its_switch_is_off() {
        let all = places(&["atms", "real_estate", "gun_shops", "banks"]);
        for hash in [ATMS, REAL_ESTATE, SHOPS, 0x255E_422A, 0x9E20_C73C] {
            assert_eq!(decide(hash, &all), Decision::Release, "{hash:08X}");
        }
        let none = places(&[]);
        assert_eq!(decide(ATMS, &none), Decision::Keep("atms off"));
        assert_eq!(
            decide(REAL_ESTATE, &none),
            Decision::Keep("real_estate off")
        );
        assert_eq!(
            decide(SHOPS, &none),
            Decision::Keep("every shop switch off")
        );
        // Categories with no switch of their own are always released.
        assert_eq!(decide(0x255E_422A, &none), Decision::Release);
        assert_eq!(decide(0x84ED_18E1, &none), Decision::Release);
        // Any one shop type releases the game's shop category.
        for shop in SHOP_TYPES {
            assert_eq!(decide(SHOPS, &places(&[shop])), Decision::Release, "{shop}");
        }
        assert_eq!(
            decide(SHOPS, &places(&["banks", "atms"])),
            Decision::Keep("every shop switch off")
        );
        // Server defaults: real estate kept, the rest released.
        let defaults = features(true, false);
        assert_eq!(
            decide(REAL_ESTATE, &defaults),
            Decision::Keep("real_estate off")
        );
        assert_eq!(decide(SHOPS, &defaults), Decision::Release);
    }

    #[test]
    fn the_held_line_names_each_hold_and_its_thread() {
        let found = Found {
            holders: vec![
                Holder {
                    thread: 12,
                    category: ATMS,
                },
                Holder {
                    thread: 12,
                    category: REAL_ESTATE,
                },
                Holder {
                    thread: 99,
                    category: 0x255E_422A,
                },
            ],
            held: vec![ATMS, REAL_ESTATE, 0x255E_422A, 0xC8D9_5C91],
        };
        let line = held_line(
            &found,
            |holder| {
                if holder.thread == 12 {
                    Holding::Alive(0x5B5E_EFFE)
                } else {
                    Holding::Gone
                }
            },
            |category| decide(category, &places(&["atms"])),
        );
        assert_eq!(
            line,
            "places: held by the story: atms (1C7A8485) by thread 12 (5B5EEFFE), realestate \
             (8A6A62BF) by thread 12 (5B5EEFFE, kept: real_estate off), 255E422A by thread 99 \
             (gone); held with no holder entry: C8D95C91"
        );
        let nothing = Found {
            holders: Vec::new(),
            held: Vec::new(),
        };
        assert_eq!(
            held_line(&nothing, |_| Holding::Gone, |_| Decision::Release),
            "places: nothing held"
        );
    }

    #[test]
    fn the_idle_entry_follows_the_setting() {
        assert_eq!(wanted_entry(&features(true, false)), Patch::Removed);
        assert_eq!(wanted_entry(&features(true, true)), Patch::Game);
    }

    #[test]
    fn the_log_line_names_every_switch() {
        let line = describe(&features(true, false));
        assert!(line.contains("map_revealed on"), "{line}");
        assert!(line.contains("map_idle_entry off"), "{line}");
        assert!(line.contains("places on: banks, gun_shops"), "{line}");
        assert!(line.contains("places off: real_estate"), "{line}");
        assert!(line.contains("activities off") && line.contains("world_events off"));
        let lines = [
            entry_line(Applied::Changed(Patch::Removed)),
            entry_line(Applied::Already(Patch::Game)),
            entry_line(Applied::Missing(romevi_game::map::Missing::NotLoaded)),
            entry_line(Applied::Unexpected([0xAB; romevi_game::map::WINDOW])),
            entry_line(Applied::ReadOnly),
        ];
        assert!(lines[0].contains("removed"));
        assert!(lines[1].contains("game's own"));
        assert!(lines[2].contains("waits"));
        assert!(lines[3].contains("NOT changed") && lines[3].contains("ABAB"));
        assert!(lines[4].contains("NOT changed"));
    }
}
