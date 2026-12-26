// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped's fall on a resource's request (protocol 41): its number and length in the ped's
//! detail, and what a game can do with shared peds ([`PedSupport`]).

use serde::{Deserialize, Serialize};

/// The shortest fall a resource may ask for, in milliseconds.
pub const KNOCK_DOWN_MIN_MS: u16 = 250;

/// The longest fall a resource may ask for, in milliseconds.
pub const KNOCK_DOWN_MAX_MS: u16 = 10_000;

/// The number of the fall after the one numbered `number`. It skips 0, which means the ped never
/// fell.
pub fn next_fall(number: u16) -> u16 {
    number.wrapping_add(1).max(1)
}

/// Whether a ped's detail may carry fall `number` lasting `ms` milliseconds: both 0 (it never
/// fell), or a fall's number with a length a resource may ask for.
pub fn fall_valid(number: u16, ms: u16) -> bool {
    (number == 0 && ms == 0)
        || (number != 0 && (KNOCK_DOWN_MIN_MS..=KNOCK_DOWN_MAX_MS).contains(&ms))
}

/// What a game can do with shared peds, from its own checks: sent once a session. Where it says
/// no, the server answers a resource `false, 'unsupported'`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PedSupport {
    /// It can make a ped it simulates fall and get up by itself (`ped:KnockDown`).
    #[serde(default)]
    pub knock_down: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_fall_skips_zero() {
        assert_eq!(next_fall(0), 1);
        assert_eq!(next_fall(1), 2);
        assert_eq!(next_fall(u16::MAX), 1);
    }

    #[test]
    fn a_fall_is_valid_only_with_its_length() {
        assert!(fall_valid(0, 0));
        assert!(fall_valid(1, KNOCK_DOWN_MIN_MS));
        assert!(fall_valid(u16::MAX, KNOCK_DOWN_MAX_MS));
        assert!(!fall_valid(0, KNOCK_DOWN_MIN_MS));
        assert!(!fall_valid(1, 0));
        assert!(!fall_valid(1, KNOCK_DOWN_MIN_MS - 1));
        assert!(!fall_valid(1, KNOCK_DOWN_MAX_MS + 1));
    }
}
