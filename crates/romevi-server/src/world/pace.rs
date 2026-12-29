// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How often the games send their players' state: the owner's `sync_rate`, and what is asked of
//! them while many play. The server tells each game (`Features::sync_every`); one that does not
//! know the word sends 20 a second, which is always taken.
use std::collections::BTreeMap;

use romevi_session::datagram::SPACING;

use crate::config::{Setting, Takes, Value, place};

/// The setting's console name.
const SYNC_RATE: &str = "sync_rate";
/// The rates an owner may set, in syncs a second, and the one when they set none.
const RATES: (u64, u64) = (20, 60);
const DEFAULT_RATE: u64 = 40;
/// Milliseconds between two syncs at the slowest rate.
const MOST_APART: u16 = SPACING.as_millis() as u16;
const MS_PER_SECOND: u64 = 1000;
/// With this many players on, the games are asked for the slowest rate: every sync costs the
/// server, and there each costs more...
const MANY: usize = 128;
/// ...until there are this few again.
const FEW: usize = 112;

pub(crate) const SETTINGS: &[Setting] = &[Setting::live(
    SYNC_RATE,
    place("network", SYNC_RATE),
    Takes::Whole(RATES.0, RATES.1, " a second"),
    Value::Whole(DEFAULT_RATE),
    module_path!(),
)];

/// Milliseconds between two syncs, as the owner set it.
pub(crate) fn owners(convars: &BTreeMap<String, String>) -> u16 {
    let rate = convars
        .get(SYNC_RATE)
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map_or(DEFAULT_RATE, |rate| rate.clamp(RATES.0, RATES.1));
    u16::try_from(MS_PER_SECOND / rate).map_or(MOST_APART, |every| every.min(MOST_APART))
}

/// Milliseconds between two syncs a game is asked for, with the owner's `every` and `many` on.
pub(crate) fn asked(every: u16, many: bool) -> u16 {
    if many { MOST_APART } else { every }
}

/// Whether `players` are many, when they were (`before`) or were not.
pub(crate) fn many(players: usize, before: bool) -> bool {
    players >= if before { FEW } else { MANY }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_s_rate_is_kept_within_what_games_do() {
        let every = |rate: &str| owners(&BTreeMap::from([(SYNC_RATE.into(), rate.into())]));
        assert_eq!(owners(&BTreeMap::new()), 25);
        for (rate, apart) in [("20", 50), ("5", 50), ("60", 16), ("900", 16), ("x", 25)] {
            assert_eq!(every(rate), apart, "{rate}");
        }
    }

    #[test]
    fn many_players_are_asked_for_the_slowest_rate() {
        assert_eq!(asked(25, false), 25);
        assert_eq!(asked(25, true), 50);
    }

    #[test]
    fn a_player_who_comes_and_goes_does_not_turn_the_pace_back_and_forth() {
        assert!(!many(127, false));
        assert!(many(128, false));
        assert!(many(127, true));
        assert!(!many(111, true));
    }
}
