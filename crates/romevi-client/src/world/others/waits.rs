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
    fn told(self) -> &'static str {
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
        *waiting = Waiting::Free;
        return None;
    }
    let wanted = if flags.getting_up {
        Some(WaitKind::GetUp)
    } else if flags.falling && !flags.player_airborne {
        Some(WaitKind::Fall)
    } else {
        None
    };
    let Some(wanted) = wanted.filter(|_| !flags.far) else {
        *waiting = Waiting::Free;
        return None;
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
        Waiting::Free | Waiting::Since { .. } | Waiting::Spent(_) => {
            *waiting = Waiting::Since {
                began: now,
                kind: wanted,
            };
            Some(wanted)
        }
    }
}

/// A stand-in the game has limp: a wait after it starts anew.
pub(super) fn lie_limp(waiting: &mut Waiting) {
    *waiting = Waiting::Free;
}

/// Whether a stand-in on foot (`ped`, following `pose`) waits this frame, and what it is told
/// then; `held`: one of its acts plays.
pub(super) fn wait(
    game: &Game,
    stand_in: &mut StandIn,
    ped: &Value,
    pose: &Transform,
    held: bool,
    now: Instant,
) -> Option<&'static str> {
    let getting_up = game.bool(native!("IS_PED_GETTING_UP"), std::slice::from_ref(ped));
    let falling = !getting_up && game.bool(native!("IS_PED_FALLING"), std::slice::from_ref(ped));
    // Unknown coords: far, so it follows as it did before waits.
    let far = (getting_up || falling)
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
    decide(&mut stand_in.waiting, flags, now).map(WaitKind::told)
}
