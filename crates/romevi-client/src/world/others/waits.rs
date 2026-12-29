// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A stand-in that gets up or falls waits before it is walked after its player again: a walk
//! task given then would cut the game's get-up (leaving a stiff pose) or replace a fall off a
//! ledge. Each wait is bounded, so a ped the game keeps reporting does not stand still for good.

use std::time::{Duration, Instant};

use romevi_session::{Transform, action};
use serde_json::{Value, json};

use super::stand_in::StandIn;
use crate::game::motion::distance;
use crate::game::motion::steer::PUT_DISTANCE;
use crate::game::{Game, native};

/// The longest a stand-in waits for its get-up: an estimate of the game's longest get-up, to tune
/// in the game.
const LONGEST_GET_UP: Duration = Duration::from_secs(3);
/// The longest a stand-in waits for a fall to land: an estimate, to tune in the game (a longer
/// fall is a jump or a drop its player made, which the following shows).
const LONGEST_FALL: Duration = Duration::from_secs(1);
/// How long a stand-in that was limp waits as for a get-up while the game does not say it gets
/// up yet (it may not on the frames right after its ragdoll ends or it is told to get up): an
/// estimate, to tune in the game.
const GET_UP_SETTLES: Duration = Duration::from_millis(500);

/// What a stand-in waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WaitKind {
    GetUp,
    Fall,
}

impl WaitKind {
    /// The longest it waits for this.
    fn longest(self) -> Duration {
        match self {
            Self::GetUp => LONGEST_GET_UP,
            Self::Fall => LONGEST_FALL,
        }
    }

    /// What it is told while it waits, for the check line and the flight recorder.
    pub(super) fn told(self) -> &'static str {
        match self {
            Self::GetUp => "get up",
            Self::Fall => "fall",
        }
    }
}

/// Where a stand-in is with its waits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Waiting {
    /// Not waiting: followed as usual.
    #[default]
    Free,
    /// Limp until `since`, or told to get up then: the game may not say it gets up on the first
    /// frames after, so it waits as for a get-up for [`GET_UP_SETTLES`].
    Risen { since: Instant },
    /// Waiting for `kind` since `began`.
    Since { began: Instant, kind: WaitKind },
    /// Its wait for `kind` ran out while the game still reports it: followed until the game no
    /// longer does. Another kind starts a wait of its own.
    Spent(WaitKind),
}

/// What the game and its player say of a stand-in this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct WaitFlags {
    /// The game has it limp.
    pub limp: bool,
    /// The game has it getting up.
    pub getting_up: bool,
    /// The game has it falling.
    pub falling: bool,
    /// Its player jumps, climbs or is in the air, or one of its acts plays: a fall is theirs.
    pub player_airborne: bool,
    /// It is too far from its player's place to wait: it is put there.
    pub far: bool,
}

/// What a stand-in waits for this frame (none: it follows its player), its `waiting` updated.
pub(super) fn decide(waiting: &mut Waiting, flags: WaitFlags, now: Instant) -> Option<WaitKind> {
    if flags.limp {
        lie_limp(waiting, now);
        return None;
    }
    if flags.far {
        *waiting = Waiting::Free;
        return None;
    }
    let wanted = if flags.getting_up {
        WaitKind::GetUp
    } else if flags.falling && !flags.player_airborne {
        WaitKind::Fall
    } else {
        return settle(waiting, now);
    };
    match *waiting {
        Waiting::Since { began, kind } if kind == wanted => {
            if now.saturating_duration_since(began) < kind.longest() {
                Some(kind)
            } else {
                *waiting = Waiting::Spent(kind);
                None
            }
        }
        Waiting::Spent(kind) if kind == wanted => None,
        Waiting::Free | Waiting::Risen { .. } | Waiting::Since { .. } | Waiting::Spent(_) => {
            *waiting = Waiting::Since {
                began: now,
                kind: wanted,
            };
            Some(wanted)
        }
    }
}

/// A stand-in the game reports neither getting up nor falling: one just up from lying limp
/// waits as for a get-up until [`GET_UP_SETTLES`] has passed, any other is free.
fn settle(waiting: &mut Waiting, now: Instant) -> Option<WaitKind> {
    match *waiting {
        Waiting::Risen { since } if now.saturating_duration_since(since) < GET_UP_SETTLES => {
            Some(WaitKind::GetUp)
        }
        _ => {
            *waiting = Waiting::Free;
            None
        }
    }
}

/// A stand-in the game has limp at `now`: once it is up, it waits a moment for the game to say
/// it gets up, and a wait after that starts anew.
pub(super) fn lie_limp(waiting: &mut Waiting, now: Instant) {
    *waiting = Waiting::Risen { since: now };
}

/// What the game says of a stand-in's body this frame, asked once before its acts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Posture {
    /// It is limp.
    pub limp: bool,
    /// It is getting up.
    pub getting_up: bool,
    /// It is falling (asked only when it is not getting up).
    pub falling: bool,
}

/// What the game says of `ped`'s body: limp only asked when its ragdoll is allowed (one that may
/// not ragdoll is never limp), falling only when it is not getting up.
pub(super) fn posture(game: &Game, ped: &Value, ragdoll_allowed: bool) -> Posture {
    let limp = ragdoll_allowed && game.bool(native!("IS_PED_RAGDOLL"), std::slice::from_ref(ped));
    let getting_up = game.bool(native!("IS_PED_GETTING_UP"), std::slice::from_ref(ped));
    let falling = !getting_up && game.bool(native!("IS_PED_FALLING"), std::slice::from_ref(ped));
    Posture {
        limp,
        getting_up,
        falling,
    }
}

/// What a stand-in on foot (`ped`, following `pose`, its `body` as the game says) waits for this
/// frame; `held`: one of its acts plays.
pub(super) fn wait(
    game: &Game,
    stand_in: &mut StandIn,
    ped: &Value,
    (pose, body): (&Transform, Posture),
    held: bool,
    now: Instant,
) -> Option<WaitKind> {
    let Posture {
        getting_up,
        falling,
        ..
    } = body;
    let risen = matches!(stand_in.waiting, Waiting::Risen { .. });
    // Unknown coords: far, so it follows as it did before waits.
    let far = (getting_up || falling || risen)
        && game
            .vector(native!("GET_ENTITY_COORDS"), &[ped.clone(), json!(true)])
            .is_none_or(|at| distance(at, pose.position()) > PUT_DISTANCE);
    let flags = WaitFlags {
        limp: false,
        getting_up,
        falling,
        player_airborne: held
            || pose
                .action()
                .has(action::IN_AIR | action::JUMPING | action::CLIMBING),
        far,
    };
    decide(&mut stand_in.waiting, flags, now)
}
