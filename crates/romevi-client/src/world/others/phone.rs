// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The phone in a stand-in's hand, as its player holds theirs: their samples carry the phone's
//! state ([`romevi_session::action::PHONE`]), and the stand-in is given a phone in that state,
//! has its state changed, or has it taken away.
//!
//! A phone is not made for a closing state (there is nothing to take out), nor for a stand-in in
//! a vehicle or dead; changes are at least [`MIN_CHANGE`] apart, so a phone flicking between two
//! states is not made over and over.

use std::time::{Duration, Instant};

use romevi_session::{Transform, action, phone};
use serde_json::{Value, json};

use super::stand_in::StandIn;
use crate::game::{Game, native};

/// The phone a stand-in is given: the game's own model for it.
const PHONE_MODEL: u64 = 0x27FF_07A6_69B1_98F4;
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

/// The step from what a stand-in holds to what it should, `since` the last change.
pub(super) fn step(held: Option<i32>, wanted: Option<i32>, since: Option<Duration>) -> Step {
    if held == wanted || since.is_some_and(|since| since < MIN_CHANGE) {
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

/// Once a frame for a live stand-in.
pub(super) fn hold(
    game: &Game,
    stand_in: &mut StandIn,
    ped: &Value,
    pose: &Transform,
    seated: bool,
    now: Instant,
) {
    let wanted = wanted(pose, seated);
    let since = stand_in
        .phone_at
        .map(|at| now.saturating_duration_since(at));
    let done = match step(stand_in.phone, wanted, since) {
        Step::Nothing => return,
        Step::Create(state) => game.run(
            native!("_CREATE_MOBILE_PHONE_FOR_PED"),
            &[
                ped.clone(),
                json!(false),
                json!(state),
                json!(0.0),
                json!(false),
                json!(PHONE_MODEL as i64),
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
        stand_in.phone = wanted;
    }
    stand_in.phone_at = Some(now);
}
