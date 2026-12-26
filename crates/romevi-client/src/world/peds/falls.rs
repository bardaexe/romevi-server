// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A shared ped's fall on a resource's request, as steps: each new fall number lets the ped go
//! limp for the fall's time, then waits until it stood steady before it is held again. Pure:
//! the game is behind [`Body`] (`falls_game` is the game's), the time an argument.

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

/// Where a copy is in its falls. `seen` is the last fall number it took up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Fall {
    /// A copy new to this game: its detail's fall is taken as seen, never replayed.
    #[default]
    Unseen,
    Up {
        seen: u16,
    },
    /// Limp until `until`.
    Down {
        seen: u16,
        until: Instant,
    },
    /// Its time is over: it gets up. `steady` is since when it stood; at `limit` it is given up
    /// on.
    Rising {
        seen: u16,
        steady: Option<Instant>,
        limit: Instant,
    },
}

impl Fall {
    /// It is down or getting up: nothing else may move or hold it.
    pub(super) fn active(&self) -> bool {
        matches!(self, Self::Down { .. } | Self::Rising { .. })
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

/// What the copy is besides its fall.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Able {
    pub(super) dead: bool,
    /// It sits in a vehicle.
    pub(super) seated: bool,
}

/// One frame of a copy's fall: `(number, ms)` is its detail's fall now.
pub(super) fn step(
    fall: &mut Fall,
    (number, ms): (u16, u16),
    able: Able,
    body: &mut impl Body,
    now: Instant,
) -> Step {
    match *fall {
        Fall::Unseen => {
            *fall = Fall::Up { seen: number };
            Step::Nothing
        }
        Fall::Up { seen } => fall_anew(fall, (seen, number, ms), able, body, now),
        Fall::Down { until, .. } => lie(fall, number, able, until, now),
        Fall::Rising { steady, limit, .. } => rise(fall, number, able, (steady, limit), body, now),
    }
}

/// Up: a new fall number lets it go limp, once.
fn fall_anew(
    fall: &mut Fall,
    (seen, number, ms): (u16, u16, u16),
    able: Able,
    body: &mut impl Body,
    now: Instant,
) -> Step {
    if number == seen {
        return Step::Nothing;
    }
    *fall = Fall::Up { seen: number };
    if ms == 0 || able.dead || able.seated {
        return Step::Nothing;
    }
    body.release();
    if !body.go_limp(ms) {
        body.hold();
        return Step::Nothing;
    }
    let until = now + Duration::from_millis(ms.into());
    *fall = Fall::Down {
        seen: number,
        until,
    };
    Step::Falling
}

/// Down: it lies until its time is over. A fall asked meanwhile is only taken as seen.
fn lie(fall: &mut Fall, number: u16, able: Able, until: Instant, now: Instant) -> Step {
    if able.dead {
        // Never touch a dead ped: nothing is held again.
        *fall = Fall::Up { seen: number };
        return Step::Rose;
    }
    *fall = if now >= until {
        Fall::Rising {
            seen: number,
            steady: None,
            limit: now + RISE_LIMIT,
        }
    } else {
        Fall::Down {
            seen: number,
            until,
        }
    };
    Step::Falling
}

/// Getting up: held again once it stood a steady second, or at the limit when it is not limp.
fn rise(
    fall: &mut Fall,
    number: u16,
    able: Able,
    (steady, limit): (Option<Instant>, Instant),
    body: &mut impl Body,
    now: Instant,
) -> Step {
    if able.dead {
        *fall = Fall::Up { seen: number };
        return Step::Rose;
    }
    let standing = !body.limp() && !body.getting_up();
    let steady = if standing { steady.or(Some(now)) } else { None };
    if steady.is_some_and(|since| now.duration_since(since) >= STEADY) {
        body.hold();
        *fall = Fall::Up { seen: number };
        return Step::Rose;
    }
    if now >= limit {
        if !body.limp() {
            body.hold();
        }
        *fall = Fall::Up { seen: number };
        return Step::Rose;
    }
    *fall = Fall::Rising {
        seen: number,
        steady,
        limit,
    };
    Step::Falling
}
