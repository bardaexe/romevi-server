// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The framework's own holds. A category of places stays held while any script thread holds
//! it, and the story never holds some of them in free roam: so a category whose switches are all
//! off ([`kept`]) is held by the framework's own thread too, inside its own scope, once. Turned
//! on again, that hold is released once. The holds' read every few seconds
//! ([`super::holds::holds`]) sets the framework's entries aside from the story's and notes them:
//! a hold of the framework's that is no longer listed (a new session, a thread started again) is
//! made again.
//!
//! That is how it reads when a listed category is held off the map. When it is switched on
//! instead ([`super::categories::LISTED_MEANS`]), the same step lists every category with a
//! switch on and takes the framework's entry off when its switches are all off.

use std::collections::BTreeMap;

use romevi_game::holds::Holder;
use romevi_session::features::Features;
use serde_json::json;

use super::categories::{Decision, LISTED_MEANS, Listed, category, decide, kept};
use super::holds::HOLDS;
use crate::game::{Game, native};

/// The framework's own holds: each category, with the number of the holders' read that was the
/// latest when it was held (a later read must list it).
pub(super) type Own = BTreeMap<u32, u64>;

/// One step of the framework's own holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    /// Held for the first time.
    Hold(u32),
    /// Held before, but a later read did not list it: held again.
    HoldAgain(u32),
    /// Its switch is on again: released.
    Release(u32),
}

/// What to do so the framework holds exactly `wanted`: given its own holds and the last read of
/// the holders (its number, and the categories listed for the framework's thread).
pub(super) fn changes(wanted: &[u32], own: &Own, reading: Option<(u64, &[u32])>) -> Vec<Change> {
    let mut list = Vec::new();
    for category in wanted {
        match own.get(category) {
            None => list.push(Change::Hold(*category)),
            Some(held_at) => {
                let gone = reading.is_some_and(|(number, listed)| {
                    number > *held_at && !listed.contains(category)
                });
                if gone {
                    list.push(Change::HoldAgain(*category));
                }
            }
        }
    }
    for category in own.keys() {
        if !wanted.contains(category) {
            list.push(Change::Release(*category));
        }
    }
    list
}

/// Take the framework thread's holds out of a read, so the story's are judged alone: its
/// entries leave `holders`, and a category only it holds leaves `held`. The categories it held.
pub(super) fn set_aside(
    holders: &mut Vec<Holder>,
    held: &mut Vec<u32>,
    framework: u32,
) -> Vec<u32> {
    let mut ours: Vec<u32> = holders
        .iter()
        .filter(|holder| holder.thread == framework)
        .map(|holder| holder.category)
        .collect();
    ours.sort_unstable();
    ours.dedup();
    holders.retain(|holder| holder.thread != framework);
    held.retain(|category| {
        !ours.contains(category) || holders.iter().any(|holder| holder.category == *category)
    });
    ours
}

/// The log's line for a change made.
pub(super) fn line(change: Change, features: &Features) -> String {
    let why = |hash: u32| match decide(hash, features) {
        Decision::Keep(why) => why,
        Decision::Release => match LISTED_MEANS {
            Listed::Held => "its switch is on",
            Listed::Enabled => "its switches are off",
        },
    };
    match change {
        Change::Hold(hash) => format!(
            "places: {} {} (own): {}",
            LISTED_MEANS.adding(),
            category(hash),
            why(hash)
        ),
        Change::HoldAgain(hash) => format!(
            "places: the framework's own hold of {} was gone; held again ({})",
            category(hash),
            why(hash)
        ),
        Change::Release(hash) => {
            format!(
                "places: {} {} (own): {}",
                LISTED_MEANS.removed(),
                category(hash),
                why(hash)
            )
        }
    }
}

/// Once a frame in free roam, inside the framework's own scope: hold what is off, release what
/// is on again. A hold that fails stops this for the session.
pub(super) fn tick(game: &Game, features: &Features) {
    let Ok(mut state) = HOLDS.lock() else {
        return;
    };
    if state.own_stopped {
        return;
    }
    let reading = state
        .framework
        .as_ref()
        .map(|listed| (state.reads, listed.as_slice()));
    let planned = changes(&kept(features), &state.own, reading);
    for change in planned {
        let (hash, hold) = match change {
            Change::Hold(hash) | Change::HoldAgain(hash) => (hash, true),
            Change::Release(hash) => (hash, false),
        };
        if !game.run(
            native!("_SET_HELD_LOCATION_CATEGORY"),
            &[json!(hash), json!(hold)],
        ) {
            tracing::warn!(
                "places: the framework's own hold of {} could not be {}; its own holds stop for \
                 this session",
                category(hash),
                if hold { "set" } else { "released" }
            );
            state.own_stopped = true;
            return;
        }
        tracing::info!("{}", line(change, features));
        if hold {
            let reads = state.reads;
            state.own.insert(hash, reads);
        } else {
            state.own.remove(&hash);
        }
    }
}
