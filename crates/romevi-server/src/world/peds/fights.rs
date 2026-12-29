// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped's fall on a resource's request (`ped:KnockDown`): why the server refuses one, and how
//! long a ped counts as down. The `World` method is `world::rules::ped_fights`.
use std::time::Duration;

/// After its fall's time a ped still gets up: it counts as down this much longer, so a second
/// fall is not asked of a ped that is still getting up.
pub(crate) const GET_UP_ALLOWANCE: Duration = Duration::from_secs(3);

/// Why a ped does not fall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoFall {
    /// No such ped.
    Gone,
    Dead,
    /// It sits in a vehicle.
    Seated,
    /// It is down from a fall and has not got up yet.
    Down,
    /// No game simulates it, or the one that does cannot make a ped fall.
    Unsupported,
}

impl NoFall {
    /// The reason a resource hears.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::Gone => "gone",
            Self::Dead => "dead",
            Self::Seated => "in-vehicle",
            Self::Down => "down",
            Self::Unsupported => "unsupported",
        }
    }
}
