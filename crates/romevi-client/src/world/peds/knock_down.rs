// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shared ped's fall on a resource's request, as steps: it goes limp for the fall's time, then is
//! waited for until it stood steady before it is held again. Pure: the game is behind [`Body`]
//! (`fights` is the game's), the time an argument.

use std::time::{Duration, Instant};

/// A ped is held again only after it stood this long without being limp or getting up.
pub(super) const STEADY: Duration = Duration::from_secs(1);

/// A ped that is not up this long after its fall's time is given up on.
pub(super) const RISE_LIMIT: Duration = Duration::from_secs(20);

/// The game's ped, as a fall needs it.
pub(super) trait Body {
    /// Lets go of what holds it upright (no ragdoll, frozen), so it can fall.
    fn release(&mut self);
    /// Makes it go limp for `ms` milliseconds; false: this game has no way.
    fn go_limp(&mut self, ms: u16) -> bool;
    /// It lies limp.
    fn limp(&self) -> bool;
    /// It is getting up.
    fn getting_up(&self) -> bool;
    /// Holds it again as the server has it.
    fn hold(&mut self);
}

/// Where a ped is in its fall.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Fall {
    #[default]
    Up,
    /// Limp until `until`.
    Down { until: Instant },
    /// Its time is over: it gets up. `steady` is since when it stood; at `limit` it is given up
    /// on.
    Rising {
        steady: Option<Instant>,
        limit: Instant,
    },
}

impl Fall {
    /// It is down or getting up: nothing else may move or hold it.
    pub(super) fn active(self) -> bool {
        self != Self::Up
    }
}

/// What a step did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Nothing,
    /// It is down or getting up.
    Falling,
    /// It is up again (or dead, or given up on): its task starts again.
    Rose,
}

/// What the ped is besides its fall.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Able {
    pub(super) dead: bool,
    /// It sits in a vehicle.
    pub(super) seated: bool,
}

/// One frame of a ped's fall: `asked` for how many milliseconds a new one lasts, if one was asked for.
/// One asked for while it is down is dropped.
pub(super) fn step(
    fall: &mut Fall,
    asked: Option<u16>,
    able: Able,
    body: &mut impl Body,
    now: Instant,
) -> Step {
    if fall.active() && able.dead {
        // Never touch a dead ped: nothing is held again.
        *fall = Fall::Up;
        return Step::Rose;
    }
    match *fall {
        Fall::Up => match asked {
            Some(ms) if !able.dead && !able.seated => go_down(fall, ms, body, now),
            _ => Step::Nothing,
        },
        Fall::Down { until } => {
            if now >= until {
                *fall = Fall::Rising {
                    steady: None,
                    limit: now + RISE_LIMIT,
                };
            }
            Step::Falling
        }
        Fall::Rising { steady, limit } => rise(fall, (steady, limit), body, now),
    }
}

/// Up, and asked to fall: it goes limp, if this game has a way.
fn go_down(fall: &mut Fall, ms: u16, body: &mut impl Body, now: Instant) -> Step {
    body.release();
    if !body.go_limp(ms) {
        body.hold();
        return Step::Nothing;
    }
    *fall = Fall::Down {
        until: now + Duration::from_millis(ms.into()),
    };
    Step::Falling
}

/// Getting up: held again once it stood a steady second, or at the limit when it is not limp.
fn rise(
    fall: &mut Fall,
    (steady, limit): (Option<Instant>, Instant),
    body: &mut impl Body,
    now: Instant,
) -> Step {
    let limp = body.limp();
    let steady = (!limp && !body.getting_up()).then(|| steady.unwrap_or(now));
    let stands = steady.is_some_and(|since| now.duration_since(since) >= STEADY);
    if !stands && now < limit {
        *fall = Fall::Rising { steady, limit };
        return Step::Falling;
    }
    if !limp {
        body.hold();
    }
    *fall = Fall::Up;
    Step::Rose
}
