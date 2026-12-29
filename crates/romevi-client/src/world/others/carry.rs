// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who carries whom (`Order::Carries`, protocol 27): the server keeps every carry and says the
//! whole list whenever it changes and when the push stream opens. Each frame this game shows
//! every pair whose two bodies it has: the carried body (the player's own ped, or a stand-in) is
//! given to the game's own carry on the carrier's (`TASK_CARRIABLE`), so the game hangs it on
//! the carrier's shoulders and plays its own carried clip; the stand-in of a carried player is
//! not moved after its player meanwhile ([`carried`]). A pair no longer listed, or whose bodies
//! changed (a stand-in made again), is let go: the game's carry taken off the body
//! (`_REMOVE_TASK_CARRIABLE`) and the body unhooked from the carrier (`DETACH_ENTITY`).
//!
//! The game confirms the carry by naming the carrier of the body (`_GET_CARRIER_AS_PED`). One it
//! has not confirmed after [`ASKS`] asks, [`ASK_EVERY`] frames apart, is hung on the carrier at
//! [`SHOULDERS`] instead (`ATTACH_ENTITY_TO_ENTITY`), so every game still shows it.
//!
//! Needs checking in the game: that `TASK_CARRIABLE(body, 0, carrier, 0, 0)` takes a living
//! stand-in and the local player's own ped straight to carried on the shoulders, that the
//! carrier's arms follow, and that the two let-go natives put the body down cleanly.

use std::collections::BTreeMap;
use std::sync::Mutex;

use romevi_session::{Order, PlayerId};
use serde_json::{Value, json};

use crate::game::motion::vector;
use crate::game::{Game, entity, native};
use crate::world::registry;

/// Frames between two looks at a carry the game has not confirmed.
const ASK_EVERY: u32 = 30;
/// How many times the game's own carry is asked for before the body is hung by hand.
const ASKS: u32 = 4;
/// Where a carried body's root hangs on the carrier, in the carrier's frame (metres: right,
/// forward, up), as measured in the game with a body on the shoulders. Needs an in-game check.
const SHOULDERS: [f32; 3] = [-0.12, -0.02, 0.67];
/// `TASK_CARRIABLE`'s carry config and slot: 0, the game's own choice for a person.
const ANY_CARRY: u32 = 0;
/// `TASK_CARRIABLE`'s flags: none.
const NO_FLAGS: i64 = 0;
/// `ATTACH_ENTITY_TO_ENTITY`'s bone: the carrier's root.
const ROOT_BONE: i64 = 0;
/// `ATTACH_ENTITY_TO_ENTITY`'s last argument, its rotation order, as the game's scripts give it
/// for a person.
const ROTATION_ORDER: i64 = 2;
/// `DETACH_ENTITY`'s flags: the body falls freely and collides again.
const LET_FALL: bool = true;

/// A carry this game shows: the two bodies, the asks so far and the frames since the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shown {
    pub(super) body: u128,
    pub(super) carrier: u128,
    pub(super) asks: u32,
    pub(super) waited: u32,
    /// Hung on the carrier by hand: the game did not confirm its own carry.
    pub(super) hung: bool,
}

#[derive(Default)]
struct State {
    /// The server's list, `(carrier, carried)`.
    told: Vec<(u64, u64)>,
    /// What this game shows, by the player carried.
    shown: BTreeMap<u64, Shown>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// From the session thread: the last carries order of a turn is kept.
pub(crate) fn orders(received: &[Order]) {
    let Some(last) = received.iter().rev().find_map(|order| match order {
        Order::Carries(told) => Some(told.pairs.clone()),
        _ => None,
    }) else {
        return;
    };
    tracing::info!("carries: {} told", last.len());
    if let Ok(mut state) = STATE.lock() {
        state.get_or_insert_with(State::default).told = last;
    }
}

/// The session ended: nobody carries anybody. What this game shows is let go on its next frame.
pub(crate) fn clear() {
    if let Ok(mut state) = STATE.lock()
        && let Some(state) = state.as_mut()
    {
        state.told.clear();
    }
}

/// Whether a carry is still shown.
pub(crate) fn shows() -> bool {
    STATE
        .lock()
        .is_ok_and(|state| state.as_ref().is_some_and(|state| !state.shown.is_empty()))
}

/// Whether the server says `player` is carried: their stand-in is the carrier's to move.
pub(crate) fn carried(player: PlayerId) -> bool {
    STATE.lock().ok().is_some_and(|state| {
        state.as_ref().is_some_and(|state| {
            state
                .told
                .iter()
                .any(|(_, carried)| *carried == player.get())
        })
    })
}

/// Whether the server says `player` carries somebody or is carried.
pub(super) fn has_part(player: PlayerId) -> bool {
    STATE.lock().ok().is_some_and(|state| {
        (state.as_ref()).is_some_and(|state| part_in(&state.told, player.get()))
    })
}

/// Whether `player` is one of the two of a carry `told`.
pub(super) fn part_in(told: &[(u64, u64)], player: u64) -> bool {
    told.iter()
        .any(|(carrier, carried)| [*carrier, *carried].contains(&player))
}

/// What a frame does: the carries to let go (by the player carried), and the carries to show
/// now, `(carried, body, carrier)`, of `told` with `bodies` (each player's body in this game).
pub(super) fn steps(
    told: &[(u64, u64)],
    shown: &BTreeMap<u64, Shown>,
    bodies: &BTreeMap<u64, u128>,
) -> (Vec<u64>, Vec<(u64, u128, u128)>) {
    let wanted: Vec<(u64, u128, u128)> = told
        .iter()
        .filter_map(|(carrier, carried)| {
            Some((*carried, *bodies.get(carried)?, *bodies.get(carrier)?))
        })
        .collect();
    let let_go = shown
        .iter()
        .filter(|(carried, was)| {
            !wanted.iter().any(|(id, body, carrier)| {
                id == *carried && *body == was.body && *carrier == was.carrier
            })
        })
        .map(|(carried, _)| *carried)
        .collect();
    (let_go, wanted)
}

/// Whether a carry shown is to be asked for again now, and whether it is time to hang it by hand.
pub(super) fn due(shown: &Shown) -> (bool, bool) {
    let ask = !shown.hung && shown.waited >= ASK_EVERY;
    (ask && shown.asks < ASKS, ask && shown.asks >= ASKS)
}

/// The entity a native gave, as its two cells.
fn guid_of(value: &Value) -> Option<u128> {
    u128::from_str_radix(value.as_str()?, 16).ok()
}

/// Each player's body in this game: the local player's ped for `me`, a stand-in for the others.
fn bodies(game: &Game, me: Option<PlayerId>, told: &[(u64, u64)]) -> BTreeMap<u64, u128> {
    let own = game.ped().as_ref().and_then(guid_of);
    told.iter()
        .flat_map(|(carrier, carried)| [*carrier, *carried])
        .filter_map(|id| {
            let player = PlayerId::new(id);
            let body = if Some(player) == me {
                own
            } else {
                registry::stand_in(player)
            };
            Some((id, body.filter(|guid| game.valid(*guid))?))
        })
        .collect()
}

/// Once a frame: every carry the server says is shown, and the rest let go. Outside the world
/// nothing is shown.
pub(crate) fn tick(game: &Game, in_world: bool, me: Option<PlayerId>) {
    let Ok(mut guard) = STATE.lock() else {
        return;
    };
    let Some(state) = guard.as_mut() else {
        return;
    };
    let told = if in_world {
        state.told.clone()
    } else {
        Vec::new()
    };
    if told.is_empty() && state.shown.is_empty() {
        return;
    }
    let bodies = bodies(game, me, &told);
    let (let_go, wanted) = steps(&told, &state.shown, &bodies);
    for carried in let_go {
        if let Some(was) = state.shown.remove(&carried) {
            put_down(game, &was);
        }
    }
    for (carried, body, carrier) in wanted {
        let shown = state.shown.entry(carried).or_insert_with(|| {
            ask(game, body, carrier);
            Shown {
                body,
                carrier,
                asks: 1,
                waited: 0,
                hung: false,
            }
        });
        keep(game, shown);
    }
}

/// A carry shown, kept: asked for again while the game does not confirm it, hung by hand once
/// it never did.
fn keep(game: &Game, shown: &mut Shown) {
    shown.waited = shown.waited.saturating_add(1);
    let (ask_again, hang) = due(shown);
    if !ask_again && !hang {
        return;
    }
    shown.waited = 0;
    if confirmed(game, shown) {
        return;
    }
    if hang {
        tracing::warn!("carries: the game did not carry a body; hung on its carrier instead");
        hang_on(game, shown.body, shown.carrier);
        shown.hung = true;
    } else {
        ask(game, shown.body, shown.carrier);
        shown.asks += 1;
    }
}

/// Whether the game names `shown`'s carrier as its body's.
fn confirmed(game: &Game, shown: &Shown) -> bool {
    game.entity(native!("_GET_CARRIER_AS_PED"), &[entity(shown.body)])
        .as_ref()
        .and_then(guid_of)
        == Some(shown.carrier)
}

/// The game's own carry of `body` on `carrier`.
fn ask(game: &Game, body: u128, carrier: u128) {
    game.run(
        native!("TASK_CARRIABLE"),
        &[
            entity(body),
            json!(ANY_CARRY),
            entity(carrier),
            json!(ANY_CARRY),
            json!(NO_FLAGS),
        ],
    );
}

/// `body` hung on `carrier`'s shoulders by hand.
fn hang_on(game: &Game, body: u128, carrier: u128) {
    game.run(
        native!("ATTACH_ENTITY_TO_ENTITY"),
        &[
            entity(body),
            entity(carrier),
            json!(ROOT_BONE),
            vector(SHOULDERS),
            vector([0.0; 3]),
            json!(false),
            json!(false),
            json!(false),
            json!(false),
            json!(ROTATION_ORDER),
        ],
    );
}

/// A carry no longer shown: the body, when it is still in the game, is let go of.
fn put_down(game: &Game, was: &Shown) {
    if !game.valid(was.body) {
        return;
    }
    let body = entity(was.body);
    game.run(
        native!("_REMOVE_TASK_CARRIABLE"),
        std::slice::from_ref(&body),
    );
    let parent = game
        .entity(
            native!("GET_ENTITY_ATTACHED_TO"),
            std::slice::from_ref(&body),
        )
        .as_ref()
        .and_then(guid_of);
    if parent == Some(was.carrier) {
        game.run(
            native!("DETACH_ENTITY"),
            &[body, json!(LET_FALL), json!(LET_FALL)],
        );
    }
}
