// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources allow of each weapon: whether it may hurt at all, how fast it fires and how far
//! it reaches (`Fight.SetWeaponAllowed`, `SetWeaponFireRate`, `SetWeaponRange`).
use std::collections::BTreeMap;

use super::{MAX_RANGE, MAX_SHOTS_PER_SECOND};

/// What resources set of weapons; a weapon with nothing set has the server's own limits.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct WeaponLimits {
    /// Whether a weapon without a word of its own may hurt.
    all: bool,
    /// The weapons that have one.
    allowed: BTreeMap<u32, bool>,
    /// Shots a second, by weapon.
    pub(super) rates: BTreeMap<u32, f32>,
    /// Metres, by weapon.
    pub(super) ranges: BTreeMap<u32, f32>,
}

impl Default for WeaponLimits {
    fn default() -> Self {
        Self {
            all: true,
            allowed: BTreeMap::new(),
            rates: BTreeMap::new(),
            ranges: BTreeMap::new(),
        }
    }
}

impl WeaponLimits {
    /// Whether hits with `weapon` count.
    pub(crate) fn allowed(&self, weapon: u32) -> bool {
        self.allowed.get(&weapon).copied().unwrap_or(self.all)
    }

    /// Allow `weapon` or not; none for every weapon, each one's own word forgotten.
    pub(super) fn allow(&mut self, weapon: Option<u32>, allowed: bool) {
        match weapon {
            Some(weapon) => {
                self.allowed.insert(weapon, allowed);
            }
            None => {
                self.all = allowed;
                self.allowed.clear();
            }
        }
    }

    /// The word about `weapon` (none: about every weapon) goes back to the default.
    pub(super) fn forget_allowed(&mut self, weapon: Option<u32>) {
        match weapon {
            Some(weapon) => {
                self.allowed.remove(&weapon);
            }
            None => self.all = true,
        }
    }

    /// The shots a second `weapon` fires at most, when a resource said.
    pub(crate) fn rate(&self, weapon: u32) -> Option<f32> {
        self.rates.get(&weapon).copied()
    }

    /// How far a hit with `weapon` counts, when a resource said.
    pub(crate) fn range(&self, weapon: u32) -> Option<f32> {
        self.ranges.get(&weapon).copied()
    }
}

/// A fire rate a resource may set: more than 0, at most what any weapon has.
pub(super) fn valid_rate(per_second: f32) -> bool {
    per_second > 0.0 && per_second <= MAX_SHOTS_PER_SECOND as f32
}

/// A range a resource may set: more than 0, at most what any weapon has.
pub(super) fn valid_range(metres: f32) -> bool {
    metres > 0.0 && metres <= MAX_RANGE
}
