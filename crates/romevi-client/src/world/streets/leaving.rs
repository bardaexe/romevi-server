// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Every street car that is to go waits here until nothing holds on to it. Deleting a car is not
//! free of risk: the game keeps each car's seat reservations, which people about to get in post
//! to a getting-in job a frame later, and it crashed reading them (`title+0x1b392d5`, 25 to 35 ms
//! after) when a car was deleted while something still held on to it. So no car of the streets
//! is deleted where it is found to go (an empty routing bucket's sweep, one a copy stands for,
//! one refused, one accepted and never listed, a car that drives itself): it is queued with its
//! people ([`leave`]), and each look [`drain`] reads what is around the queued cars
//! (`super::holding`) and deletes at most [`LEAVING_PER_LOOK`] of those nothing holds on to
//! ([`holds`]), the ones that must go first, then the oldest ([`order`]). A car held stays queued
//! and is read again the next look: boarding is over in seconds, and a double left a while longer
//! is only seen, while a crash ends the game. A pedestrian on foot goes at once, as before.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::Kind;

use crate::game::Game;

use super::deletions::delete;
use super::ghosts::{Around, Kept, kept};
use super::holding::around;
use super::state::Streets;
use super::tick::{Census, Framework};

/// Cars deleted in one look at most: a burst of deletions in one frame came just before every
/// crash. At four looks a second, eight cars a second; to be tuned in the game.
pub(super) const LEAVING_PER_LOOK: usize = 2;

/// How long someone close to a car that must go keeps it: nearness only stands in for boarding,
/// and a double parked on a busy pavement must go in the end. The longest a double was meant to
/// be seen ([`super::cover::COPY_WAIT`]).
pub(super) const CLEAR_WAIT: Duration = Duration::from_secs(10);

/// A car held this long is told of in the log again.
pub(super) const TELL_STUCK: Duration = Duration::from_secs(60);

/// Whether a queued one must go, or may stay when something holds on to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Need {
    /// A car that drives itself: one held is let be, and watched again from nought.
    MayStay,
    /// A double, a refusal, an empty bucket's: it waits until nothing holds on to it.
    MustGo,
}

/// One of this game's own queued to go.
#[derive(Clone, Debug)]
pub(super) struct Leaving {
    pub(super) guid: u128,
    pub(super) kind: Kind,
    /// When it was queued (queuing it again does not change it).
    pub(super) since: Instant,
    /// The people in a car, by pool handle and value: they go just before it.
    pub(super) riders: Vec<(u32, u128)>,
    pub(super) need: Need,
    /// What the log said of it being held: nothing, once, or once more at [`TELL_STUCK`].
    pub(super) told: Told,
}

/// What the log said of a queued car being held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Told {
    #[default]
    Nothing,
    Held,
    Stuck,
}

impl Leaving {
    /// A new one, queued at `now`, nothing told yet.
    pub(super) fn new(guid: u128, kind: Kind, need: Need, now: Instant) -> Self {
        Self {
            guid,
            kind,
            since: now,
            riders: Vec::new(),
            need,
            told: Told::Nothing,
        }
    }
}

/// Queue one to go; one queued already keeps its place and its time.
pub(super) fn leave(streets: &mut Streets, handle: u32, leaving: Leaving) {
    streets.leaving.entry(handle).or_insert(leaving);
}

/// Why a queued car stays now, or `None` when it may go: one that may stay as [`kept`] says;
/// one that must go whatever its kind, while anything hangs on it, hangs on it or someone near
/// gets into a vehicle (a read that failed holds it), and while someone is close only until it
/// has `waited` [`CLEAR_WAIT`].
pub(super) fn holds(around: &Around, need: Need, waited: Duration) -> Option<Kept> {
    match need {
        Need::MayStay => kept(around),
        Need::MustGo => kept(&Around {
            car: Some(true),
            nearest_person: if waited >= CLEAR_WAIT {
                Some(f32::INFINITY)
            } else {
                around.nearest_person
            },
            ..*around
        }),
    }
}

/// The queued ones in the order they are dealt with: those that must go first, then the oldest.
pub(super) fn order(leaving: &BTreeMap<u32, Leaving>) -> Vec<u32> {
    let mut handles: Vec<(bool, Instant, u32)> = leaving
        .iter()
        .map(|(handle, one)| (one.need == Need::MayStay, one.since, *handle))
        .collect();
    handles.sort();
    handles.into_iter().map(|(_, _, handle)| handle).collect()
}

/// What the log tells of a car held after `waited`, given what it told already: the first time,
/// and once more at [`TELL_STUCK`].
pub(super) fn tell(told: Told, waited: Duration) -> Option<Told> {
    match told {
        Told::Nothing => Some(Told::Held),
        Told::Held if waited >= TELL_STUCK => Some(Told::Stuck),
        _ => None,
    }
}

/// The queue dealt with at a census: what the census no longer finds, or is the framework's
/// own, forgotten; pedestrians on foot deleted; at most [`LEAVING_PER_LOOK`] cars nothing holds on
/// to deleted with their people. `player` is where the player stands.
pub(super) fn drain(
    game: &Game,
    streets: &mut Streets,
    (census, framework): (&Census, &Framework),
    player: [f32; 3],
    now: Instant,
) {
    let mut deleted = 0;
    for handle in order(&streets.leaving) {
        let Some(one) = streets.leaving.remove(&handle) else {
            continue;
        };
        let Some(found) = census.find(handle).filter(|found| !framework.has(found)) else {
            continue;
        };
        if one.kind != Kind::Vehicle {
            delete(game, streets, handle, one.guid, now);
        } else if deleted < LEAVING_PER_LOOK {
            let around = around(game, census, (found, one.guid), player);
            match holds(&around, one.need, now.saturating_duration_since(one.since)) {
                None => {
                    go(game, streets, (census, framework), (handle, &one), now);
                    deleted += 1;
                }
                Some(why) => stay(streets, handle, one, why, now),
            }
        } else {
            streets.leaving.insert(handle, one);
        }
    }
}

/// Car `handle` deleted, its people first (those the census still finds and that are not the
/// framework's).
fn go(
    game: &Game,
    streets: &mut Streets,
    (census, framework): (&Census, &Framework),
    (handle, one): (u32, &Leaving),
    now: Instant,
) {
    for (rider, value) in &one.riders {
        if census
            .find(*rider)
            .is_some_and(|found| !framework.has(found))
        {
            delete(game, streets, *rider, *value, now);
        }
    }
    if one.need == Need::MayStay {
        tracing::info!(
            "streets: a car of the game's traffic moved with nobody in it near the player; deleted"
        );
    }
    delete(game, streets, handle, one.guid, now);
}

/// Car `handle` held by `why`: one that may stay is let be (a car that drives itself is watched
/// again from nought), one that must go stays queued; the log tells of it as [`tell`] says.
fn stay(streets: &mut Streets, handle: u32, mut one: Leaving, why: Kept, now: Instant) {
    let waited = now.saturating_duration_since(one.since);
    match one.need {
        Need::MayStay => {
            tracing::info!(
                "streets: a car of the game's traffic moved with nobody in it near the player; kept: {}",
                why.reason()
            );
        }
        Need::MustGo => {
            if let Some(told) = tell(one.told, waited) {
                tracing::info!(
                    "streets: a car of the game's own that is to go, queued {} s; held: {}",
                    waited.as_secs(),
                    why.reason()
                );
                one.told = told;
            }
            streets.leaving.insert(handle, one);
        }
    }
}
