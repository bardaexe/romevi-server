// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The phone in a stand-in's hand, as its player holds theirs: their samples carry the phone's
//! state ([`romevi_session::action::PHONE`]), and the stand-in is given a phone in that state,
//! has its state changed, or has it taken away.
//!
//! A phone is not made for a closing state (there is nothing to take out), nor for a stand-in in
//! a vehicle or dead; changes are at least [`MIN_CHANGE`] apart, so a phone flicking between two
//! states is not made over and over.
//!
//! The phone is the one the server keeps for its player (the order `phoneModels`), else the
//! game's first; a phone held when its player's changes is put away and the new one taken out.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use romevi_session::{Order, PlayerId, Transform, action, phone};
use serde_json::{Value, json};

use super::stand_in::StandIn;
use crate::game::{Game, native};

/// The phone a stand-in is given when the server keeps none for its player: the first of the
/// game's own ([`phone::MODELS`]).
const PHONE_MODEL: u64 = phone::MODELS[0];

/// The phone the server keeps for each player, by player.
static MODELS: Mutex<BTreeMap<u64, u64>> = Mutex::new(BTreeMap::new());

fn models() -> std::sync::MutexGuard<'static, BTreeMap<u64, u64>> {
    MODELS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `received`'s phone models into `table` ([`romevi_session::order::PhoneModels::apply`]).
pub(crate) fn read(table: &mut BTreeMap<u64, u64>, received: &[Order]) {
    for order in received {
        if let Order::PhoneModels(models) = order {
            models.apply(table);
        }
    }
}

/// From the session thread: the server's orders of one synchronisation.
pub(crate) fn orders(received: &[Order]) {
    read(&mut models(), received);
}

/// A seat taken back: the models are sent again.
pub(crate) fn clear() {
    models().clear();
}

/// The phone player `id`'s stand-in holds.
fn model_of(id: PlayerId) -> u64 {
    models().get(&id.get()).copied().unwrap_or(PHONE_MODEL)
}
/// The shortest time between two changes of a stand-in's phone.
pub(super) const MIN_CHANGE: Duration = Duration::from_millis(250);

/// What a stand-in's phone should be: none in a vehicle, dead, or when its player holds none.
pub(super) fn wanted(pose: &Transform, seated: bool) -> Option<i32> {
    let act = pose.action();
    if seated || pose.ride().is_some() || act.has(action::DEAD) {
        return None;
    }
    action::phone_state(act.flags)
}

/// A state the phone is put away in: one there is no phone to make for.
fn closing(state: i32) -> bool {
    matches!(state, phone::CLOSING | phone::CLOSING_FROM_CAMERA)
}

/// What to do to a stand-in's phone: (what it holds now, what it should hold).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Create(i32),
    Put(i32),
    Destroy,
    Nothing,
}

/// The step from what a stand-in holds to what it should, `since` the last change. `other_model`:
/// the phone it holds is not the one its player has now, so it is put away first.
pub(super) fn step(
    held: Option<i32>,
    wanted: Option<i32>,
    since: Option<Duration>,
    other_model: bool,
) -> Step {
    if since.is_some_and(|since| since < MIN_CHANGE) {
        return Step::Nothing;
    }
    if held.is_some() && other_model {
        return Step::Destroy;
    }
    if held == wanted {
        return Step::Nothing;
    }
    match (held, wanted) {
        (Some(_), None) => Step::Destroy,
        (None, Some(state)) if closing(state) => Step::Nothing,
        (None, Some(state)) => Step::Create(state),
        (Some(_), Some(state)) => Step::Put(state),
        (None, None) => Step::Nothing,
    }
}

/// Once a frame for player `id`'s live stand-in.
pub(super) fn hold(
    game: &Game,
    stand_in: &mut StandIn,
    id: PlayerId,
    ped: &Value,
    pose: &Transform,
    seated: bool,
    now: Instant,
) {
    let wanted = wanted(pose, seated);
    let model = model_of(id);
    let since = stand_in
        .phone_at
        .map(|at| now.saturating_duration_since(at));
    let other_model = stand_in.phone_model != model;
    let step = step(stand_in.phone, wanted, since, other_model);
    let done = match step {
        Step::Nothing => return,
        Step::Create(state) => game.run(
            native!("_CREATE_MOBILE_PHONE_FOR_PED"),
            &[
                ped.clone(),
                json!(false),
                json!(state),
                json!(0.0),
                json!(false),
                json!(model as i64),
                json!(false),
            ],
        ),
        Step::Put(state) => game.run(
            native!("_SET_MOBILE_PHONE_STATE_FOR_PED"),
            &[ped.clone(), json!(state)],
        ),
        Step::Destroy => game.run(
            native!("_DESTROY_MOBILE_PHONE_FOR_PED"),
            &[ped.clone(), json!(false), json!(false)],
        ),
    };
    if done {
        stand_in.phone = if step == Step::Destroy { None } else { wanted };
        stand_in.phone_model = model;
    }
    stand_in.phone_at = Some(now);
}
