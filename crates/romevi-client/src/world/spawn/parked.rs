// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player who came to a server in the running game stands where they stood before: in their own story,
//! or on the server they left. That place is not this server's. Until the server puts them somewhere
//! (their spawn, or a teleport while a resource holds the spawn) they are parked: nobody sees them, they
//! cannot move or be hurt, and where they are is not sent ([`hides`]).
//!
//! A resource that moves the player itself, through natives, ends it too: then the place is the
//! server's. What a resource set of their person meanwhile stays as it set it.
//!
//! The same while a resource holds the camera over the sky (`crate::world::sky`), at any time in play:
//! then the camera says when it begins and ends ([`lifted`]).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::game::natives::own_ped::{self, Setting, back};
use crate::game::{Game, NamedNative};
use crate::world::sky::{self, Body};

/// How far from the old place, in metres, a player has been moved: parked, they do not move themselves.
const MOVED: f32 = 1.0;

/// What parking changes of the player's person.
const SETTINGS: [Setting; 4] = [
    Setting::Hidden,
    Setting::Frozen,
    Setting::Invincible,
    Setting::NoCollision,
];

/// The person parked, and where.
#[derive(Clone, Debug, PartialEq)]
struct Parked {
    ped: Value,
    at: [f32; 3],
}

static PARKED: Mutex<Option<Parked>> = Mutex::new(None);

/// The player's person is put away for a resource's camera over the sky.
static LIFTED: AtomicBool = AtomicBool::new(false);

fn parked() -> Option<Parked> {
    PARKED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn set(parked: Option<Parked>) {
    *PARKED.lock().unwrap_or_else(PoisonError::into_inner) = parked;
}

/// The call that parks `ped` in one `setting`.
fn put(setting: Setting, ped: &Value) -> (&'static NamedNative, Vec<Value>) {
    let (native, mut args) = back(setting, ped);
    // Each takes one or more switches after the person, all the other way round.
    for arg in args.iter_mut().skip(1) {
        *arg = json!(arg != &json!(true));
    }
    (native, args)
}

/// Park the player where they stand.
pub(crate) fn park(game: &Game) {
    let Some(ped) = game.ped() else {
        return;
    };
    let Some(at) = super::whereabouts(game, &ped) else {
        return;
    };
    hold(game, &ped, Body::Hidden);
    tracing::info!("spawn: the player is out of sight until the server places them");
    set(Some(Parked { ped, at }));
}

/// Put `ped` away; one that is [`Body::Seen`] stays in sight unless a resource hid it.
fn hold(game: &Game, ped: &Value, body: Body) {
    for setting in SETTINGS {
        let seen = setting == Setting::Hidden && body == Body::Seen && !own_ped::held(setting);
        let (native, args) = if seen {
            back(setting, ped)
        } else {
            put(setting, ped)
        };
        game.run(native, &args);
    }
}

/// Put `ped` back, except in what a resource holds.
fn put_back(game: &Game, ped: &Value) {
    for setting in SETTINGS {
        if !own_ped::held(setting) {
            let (native, args) = back(setting, ped);
            game.run(native, &args);
        }
    }
}

/// Whether the player is away for a resource's camera over the sky, once a frame: said anew each time, as
/// a teleport and a spawn put them back.
fn lifted(game: &Game) -> bool {
    let body = sky::body();
    let ped = game.ped();
    if body == Body::Free {
        if LIFTED.swap(false, Ordering::AcqRel)
            && parked().is_none()
            && let Some(ped) = ped
        {
            put_back(game, &ped);
        }
        return sky::is_held();
    }
    if let Some(ped) = ped {
        LIFTED.store(true, Ordering::Release);
        hold(game, &ped, body);
    }
    true
}

/// The server has a place for the player: they are let go, except in what a resource holds.
pub(crate) fn let_go(game: &Game) {
    let parked = parked();
    let lifted = LIFTED.swap(false, Ordering::AcqRel);
    if parked.is_none() && !lifted {
        return;
    }
    set(None);
    if let Some(ped) = game.ped().or(parked.map(|parked| parked.ped)) {
        put_back(game, &ped);
    }
}

/// Whether the player is still parked, once a frame before anything is said of where they are; `at` is
/// where the game has them. One a resource moved is let go; a new person (another model) is parked too.
pub(crate) fn hides(game: &Game, at: Option<[f32; 3]>) -> bool {
    if lifted(game) {
        return true;
    }
    let Some(parked) = parked() else {
        return false;
    };
    if at.is_some_and(|at| moved(parked.at, at)) {
        tracing::info!("spawn: the server's resource moved the player: in sight again");
        let_go(game);
        sky::give_way(game);
        return false;
    }
    if let Some(ped) = game.ped().filter(|ped| *ped != parked.ped) {
        hold(game, &ped, Body::Hidden);
        set(Some(Parked { ped, ..parked }));
    }
    true
}

fn moved(from: [f32; 3], to: [f32; 3]) -> bool {
    let apart = |axis: usize| to[axis] - from[axis];
    apart(0).hypot(apart(1)).hypot(apart(2)) > MOVED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parking_is_the_other_way_round_of_each_putting_back() {
        let ped = crate::game::entity(0xA1);
        for setting in SETTINGS {
            let (native, args) = put(setting, &ped);
            let found = romevi_natives::table()
                .find(crate::game::natives::NativeName::name(native))
                .expect("in the table");
            let wire = romevi_natives::prepare(found, &args).expect("arguments it takes");
            assert_eq!(own_ped::change(found, &wire), Some((setting, true)));
        }
    }

    #[test]
    fn only_a_real_move_ends_it() {
        assert!(!moved([10.0, 20.0, 3.0], [10.2, 20.1, 2.9]));
        assert!(moved([10.0, 20.0, 3.0], [10.0, 20.0, 60.0]));
    }
}
