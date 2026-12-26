// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a server's owner allows of resources' recordings of players: the `recordings_*`
//! settings, each within a ceiling the server keeps.

use crate::config::{Setting, Takes, Value, place};
use crate::world::recordings::Limits;
use std::collections::BTreeMap;
use std::time::Duration;

/// `recordings_max_resource_mb`: the most one resource keeps, every recording together, in MiB;
/// 0 turns recordings off.
pub(crate) const MAX_RESOURCE_MB: &str = "recordings_max_resource_mb";
/// `recordings_max_total_mb`: the most every resource keeps together, in MiB.
pub(crate) const MAX_TOTAL_MB: &str = "recordings_max_total_mb";
/// `recordings_max_at_once`: the most recordings under way on the whole server.
pub(crate) const MAX_AT_ONCE: &str = "recordings_max_at_once";
/// `recordings_max_screen_kbps`: the most kbit/s a screen recording is encoded at; a script that
/// asks for more gets this.
pub(crate) const MAX_SCREEN_KBPS: &str = "recordings_max_screen_kbps";

/// `recordings_max_minutes`: the longest one recording runs, in minutes.
pub(crate) const MAX_MINUTES: &str = "recordings_max_minutes";

/// The default most one resource keeps, in MiB (about 70 hours of voice).
const DEFAULT_RESOURCE_MB: u64 = 1024;
/// The default most every resource keeps together, in MiB.
const DEFAULT_TOTAL_MB: u64 = 8192;
/// The most either may be set to, in MiB (1 TiB).
const CEILING_MB: u64 = 1_048_576;
/// The default most recordings under way at once.
const DEFAULT_AT_ONCE: u64 = 32;
/// The most recordings under way that may be allowed: one of each kind for every seat.
const CEILING_AT_ONCE: u64 =
    (romevi_session::record::MOST_AT_ONCE_PER_PLAYER * romevi_session::PLAYER_CEILING) as u64;
/// The default longest recording, in minutes.
const DEFAULT_MINUTES: u64 = 10;
/// The longest a recording may be set to, in minutes: what a game records at most.
const CEILING_MINUTES: u64 = romevi_session::record::LONGEST_SECONDS / 60;
/// The default most kbit/s of a screen recording (about 680 MB an hour).
const DEFAULT_SCREEN_KBPS: u64 = 1500;
/// The least and the most it may be set to: what a game encodes at.
const LEAST_SCREEN_KBPS: u64 = *romevi_session::screen::BITRATES.start() as u64;
const CEILING_SCREEN_KBPS: u64 = *romevi_session::screen::BITRATES.end() as u64;
/// Bytes in a MiB.
const MIB: u64 = 1024 * 1024;

/// The settings of resources' recordings.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        MAX_RESOURCE_MB,
        place("recordings", "max_resource_mb"),
        Takes::Whole(0, CEILING_MB, " MiB"),
        Value::Whole(DEFAULT_RESOURCE_MB),
        module_path!(),
    ),
    Setting::live(
        MAX_TOTAL_MB,
        place("recordings", "max_total_mb"),
        Takes::Whole(1, CEILING_MB, " MiB"),
        Value::Whole(DEFAULT_TOTAL_MB),
        module_path!(),
    ),
    Setting::live(
        MAX_AT_ONCE,
        place("recordings", "max_at_once"),
        Takes::Whole(1, CEILING_AT_ONCE, " recordings"),
        Value::Whole(DEFAULT_AT_ONCE),
        module_path!(),
    ),
    Setting::live(
        MAX_MINUTES,
        place("recordings", "max_minutes"),
        Takes::Whole(1, CEILING_MINUTES, " minutes"),
        Value::Whole(DEFAULT_MINUTES),
        module_path!(),
    ),
    Setting::live(
        MAX_SCREEN_KBPS,
        place("recordings", "max_screen_kbps"),
        Takes::Whole(LEAST_SCREEN_KBPS, CEILING_SCREEN_KBPS, " kbit/s"),
        Value::Whole(DEFAULT_SCREEN_KBPS),
        module_path!(),
    ),
];

/// The limits the server variables `convars` set, each within its ceiling.
pub(crate) fn limits(convars: &BTreeMap<String, String>) -> Limits {
    let whole = |name: &str, least: u64, default: u64, ceiling: u64| {
        convars
            .get(name)
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|value| *value >= least)
            .unwrap_or(default)
            .min(ceiling)
    };
    Limits {
        resource: whole(MAX_RESOURCE_MB, 0, DEFAULT_RESOURCE_MB, CEILING_MB) * MIB,
        total: whole(MAX_TOTAL_MB, 1, DEFAULT_TOTAL_MB, CEILING_MB) * MIB,
        at_once: usize::try_from(whole(MAX_AT_ONCE, 1, DEFAULT_AT_ONCE, CEILING_AT_ONCE))
            .unwrap_or(usize::MAX),
        longest: Duration::from_secs(whole(MAX_MINUTES, 1, DEFAULT_MINUTES, CEILING_MINUTES) * 60),
        screen_kbps: u32::try_from(whole(
            MAX_SCREEN_KBPS,
            LEAST_SCREEN_KBPS,
            DEFAULT_SCREEN_KBPS,
            CEILING_SCREEN_KBPS,
        ))
        .unwrap_or(u32::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limits_of(pairs: &[(&str, &str)]) -> Limits {
        let convars = pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        limits(&convars)
    }

    #[test]
    fn the_defaults_the_off_switch_and_the_ceilings_hold() {
        let defaults = limits_of(&[]);
        assert_eq!(
            (defaults.resource, defaults.total, defaults.at_once),
            (1024 * MIB, 8192 * MIB, 32)
        );
        assert_eq!(defaults.screen_kbps, 1500);
        assert_eq!(limits_of(&[(MAX_SCREEN_KBPS, "9000")]).screen_kbps, 4000);
        assert_eq!(
            limits_of(&[(MAX_SCREEN_KBPS, "100")]).screen_kbps,
            1500,
            "below the least"
        );
        let set = limits_of(&[
            (MAX_RESOURCE_MB, "0"),
            (MAX_TOTAL_MB, "0"),
            (MAX_AT_ONCE, "999999"),
            (MAX_MINUTES, "999999"),
        ]);
        assert_eq!(set.resource, 0, "0 turns recordings off");
        assert_eq!(set.total, 8192 * MIB, "the total is at least 1");
        assert_eq!(defaults.longest, Duration::from_secs(600));
        assert_eq!(set.longest, Duration::from_secs(3600));
        assert_eq!(set.at_once, CEILING_AT_ONCE as usize);
    }
}
