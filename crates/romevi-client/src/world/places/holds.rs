// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The story's holds on whole categories of places: read, logged and released in the holder's
//! own scope, unless the category's switch is off.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_game::holds::Holder;
use romevi_game::image::Image;
use romevi_game::script;
use romevi_session::features::Features;

use crate::game::native;
use crate::game::natives::run;
use crate::platform::session::Session;
use serde_json::json;

/// How often the story's holds are read (and released again).
pub(super) const HOLDS_EVERY: Duration = Duration::from_secs(5);

/// The native that holds and releases a category of places.
pub(super) const HOLD: &str = "_SET_HELD_LOCATION_CATEGORY";

/// Place categories the game's scripts hold, by hash.
pub(super) const ATMS: u32 = 0x1C7A_8485;

pub(super) const SHOPS: u32 = 0x3BCF_3E4C;

pub(super) const REAL_ESTATE: u32 = 0x8A6A_62BF;

/// The categories whose names are known, for the log.
pub(super) const NAMED: [(u32, &str); 6] = [
    (ATMS, "atms"),
    (SHOPS, "shops"),
    (0x9E20_C73C, "collectibles"),
    (0x84ED_18E1, "stunts"),
    (0x602F_31AB, "basketball"),
    (REAL_ESTATE, "realestate"),
];

/// The place switches that are shops: the game's one shop category is released when any is on.
pub(super) const SHOP_TYPES: [&str; 9] = [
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
pub(super) fn category(hash: u32) -> String {
    match NAMED.iter().find(|(known, _)| *known == hash) {
        Some((_, name)) => format!("{name} ({hash:08X})"),
        None => format!("{hash:08X}"),
    }
}

/// What is done with a category the story holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Release,
    /// Left as the story has it: the switch that is off.
    Keep(&'static str),
}

/// Release every category the story holds, except one whose switch is off.
pub(super) fn decide(category: u32, features: &Features) -> Decision {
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
pub(super) struct Found {
    /// Every hold, sorted.
    pub(super) holders: Vec<Holder>,
    /// The held categories, sorted.
    pub(super) held: Vec<u32>,
}

/// One holder as the log names it: the thread's script, or that it is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holding {
    /// The thread runs this script (its hash).
    Alive(u32),
    Gone,
}

/// The line for what was found, with each hold's thread and what is done with it.
pub(super) fn held_line(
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
pub(super) struct Holds {
    pub(super) checked_at: Option<Instant>,
    /// What the last check found before releasing, to log only changes.
    pub(super) seen: Option<Found>,
    /// What the last release left held, to log only changes.
    pub(super) left: Option<Vec<u32>>,
    /// The lists did not read as this build's, and that was logged.
    pub(super) unreadable: bool,
    /// A release failed: nothing more this session.
    pub(super) stopped: bool,
}

pub(super) static HOLDS: Mutex<Holds> = Mutex::new(Holds {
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
    let Some(features) = crate::platform::features::current() else {
        return;
    };
    if !crate::platform::session::session().is_some_and(Session::in_world) {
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
        let release = [json!(holder.category), json!(false)];
        let outcome =
            unsafe { script::within(image, &thread, || run(image, native!(HOLD), &release)) };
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
