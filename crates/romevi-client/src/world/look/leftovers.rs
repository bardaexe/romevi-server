// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! People and vehicles the framework gave up on, followed until the game says they are gone. A body still
//! being created when its order was replaced or removed is not lost: the game may finish it a
//! moment later, and it would stand where it was made with nobody to take it away; it is
//! deleted once it comes. A person deleted whom the game still has is asked to go again,
//! [`DELETE_RETRY`] apart, at most [`DELETE_TRIES`] times.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::game::making::{Body, step};
use crate::game::{Game, every_style};

/// How long the game is given to remove a deleted person before it is asked again.
pub(crate) const DELETE_RETRY: Duration = Duration::from_millis(500);
/// How many times a person is deleted before it is let go (logged).
pub(crate) const DELETE_TRIES: u32 = 5;
/// The most people followed at once; past it the oldest is let go (logged).
const MAX_FOLLOWED: usize = 64;

/// One person given up on.
enum Leftover {
    /// Its creation still running.
    Coming(Body),
    /// Deleted `tries` times; looked at again from `next`.
    Going {
        ped: u128,
        tries: u32,
        next: Instant,
    },
}

/// What becomes of a deleted person at a look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Going {
    /// The game removed it.
    Gone,
    /// Not due yet.
    Wait,
    /// Still there: delete it again.
    Again,
    /// Still there after every try.
    GiveUp,
}

static LEFTOVERS: Mutex<Vec<Leftover>> = Mutex::new(Vec::new());

/// A deleted person at a look: `there` whether the game still has it, `tries` the deletions so
/// far, `due` whether it is time to look.
pub(crate) fn going(there: bool, tries: u32, due: bool) -> Going {
    if !there {
        Going::Gone
    } else if !due {
        Going::Wait
    } else if tries >= DELETE_TRIES {
        Going::GiveUp
    } else {
        Going::Again
    }
}

/// A body whose order was dropped: deleted now when it is there, followed while it is still
/// being created, forgotten when nothing was asked of the game yet.
pub(super) fn abandon(game: &Game, body: Body, now: Instant) {
    if let Some(ped) = body.live() {
        retire(game, ped, now);
    } else {
        dropped(body);
    }
}

/// A copy of a shared entity or of another player's car dropped, whatever its making had come to:
/// one still being created is followed and deleted once it comes. A live one is the caller's.
pub(crate) fn dropped(body: Body) {
    if comes_late(&body) {
        follow(Leftover::Coming(body));
    }
}

/// Whether the game may still finish `body` after it is dropped.
fn comes_late(body: &Body) -> bool {
    matches!(body, Body::Creating(..))
}

/// Delete `ped` and follow it until the game says it is gone.
pub(super) fn retire(game: &Game, ped: u128, now: Instant) {
    every_style::forget(ped);
    game.delete(ped);
    follow(Leftover::Going {
        ped,
        tries: 1,
        next: now + DELETE_RETRY,
    });
}

fn follow(leftover: Leftover) {
    let mut leftovers = LEFTOVERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if leftovers.len() >= MAX_FOLLOWED {
        leftovers.remove(0);
        tracing::warn!("look: more than {MAX_FOLLOWED} people given up on; the oldest is let go");
    }
    leftovers.push(leftover);
}

/// Whether a person is still followed.
pub(super) fn any() -> bool {
    !LEFTOVERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_empty()
}

/// Once a frame, on the main thread.
pub(super) fn tick(game: &Game, now: Instant) {
    let mut leftovers = LEFTOVERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let followed = std::mem::take(&mut *leftovers);
    let mut late = Vec::new();
    for leftover in followed {
        match leftover {
            Leftover::Coming(mut body) => {
                let mut starts = 0;
                step(game, &mut body, [0.0; 3], 0.0, false, &mut starts, &|| {
                    "a person given up on".to_owned()
                });
                if let Some(ped) = body.live() {
                    tracing::info!("a copy given up on came late; it is deleted");
                    late.push(ped);
                } else if body.making() {
                    leftovers.push(Leftover::Coming(body));
                }
            }
            Leftover::Going { ped, tries, next } => {
                match going(game.valid(ped), tries, now >= next) {
                    Going::Gone => {}
                    Going::Wait => leftovers.push(Leftover::Going { ped, tries, next }),
                    Going::Again => {
                        game.delete(ped);
                        leftovers.push(Leftover::Going {
                            ped,
                            tries: tries + 1,
                            next: now + DELETE_RETRY,
                        });
                    }
                    Going::GiveUp => tracing::warn!(
                        "look: person {ped:032X} is still there after {DELETE_TRIES} deletions; \
                         it is let go"
                    ),
                }
            }
        }
    }
    drop(leftovers);
    for ped in late {
        retire(game, ped, now);
    }
}
