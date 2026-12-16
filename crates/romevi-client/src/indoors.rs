// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Sprint indoors: the local player runs and sprints inside buildings, homes and shops as they do
//! outdoors, on every server, with nothing to turn on.
//!
//! The game holds a ped to a walk indoors through two of its ped config flags: one that allows a
//! sprint in an interior, and one that keeps shops to a walk. Four times a second, while the
//! player is in the server's world, the first is kept on and the second off on the local
//! player's ped, with the game's own natives (no patch, no hook): the game's scripts clear them
//! now and then (a safe house, a respawn), and a new ped is checked at once. Other players'
//! stand-ins get both once, when they are made ([`free`]). Nothing is ever put back: there is
//! no off.
//!
//! The flags' ids are checked against the game's own table of their names before anything is
//! set: a flag whose record is not as expected is left alone, and that is logged once.

// The two flag ids and the four-times-a-second check are from "Sprint Indoors & Hotel Fast Travel"
// 1.0.1 (https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel, commit 1d09979).
// MIT, Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors; the notice is in
// `NOTICE.md`.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use romevi_game::image::Image;
use serde_json::{Value, json};

use crate::game::Game;
use crate::game::local::Reading;

/// A ped config flag: where its record is in the game's table of their names
/// (`ePedScriptConfigFlags`, records of a case-kept joaat of the name, the value, and a zero),
/// the name's hash, and its id.
struct Flag {
    name: &'static str,
    offset: u64,
    hash: u32,
    id: i64,
}

/// `PCF_CanSprintInInterior`: kept on.
const CAN_SPRINT_IN_INTERIOR: Flag = Flag {
    name: "PCF_CanSprintInInterior",
    offset: 0x61F_1DB4,
    hash: 0x3651_C2F2,
    id: 535,
};

/// `PCF_EnableShopSpeedRestrictions`: kept off.
const SHOP_SPEED_RESTRICTIONS: Flag = Flag {
    name: "PCF_EnableShopSpeedRestrictions",
    offset: 0x61F_1C64,
    hash: 0x711A_97FB,
    id: 507,
};

/// How often the flags are checked.
const EVERY: Duration = Duration::from_millis(250);

/// Whether a flag's 12-byte record is the one expected: its name's hash, its id, then zero.
fn record_matches(record: &[u8; 12], flag: &Flag) -> bool {
    let word = |at: usize| {
        u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]])
    };
    word(0) == flag.hash && i64::from(word(4) as i32) == flag.id && word(8) == 0
}

fn known(image: &Image, flag: &Flag) -> bool {
    image
        .read::<12>(image.at(flag.offset))
        .is_some_and(|record| record_matches(&record, flag))
}

/// Whether each flag is as expected in this game, read once.
fn flags(image: &Image) -> (bool, bool) {
    static KNOWN: OnceLock<(bool, bool)> = OnceLock::new();
    *KNOWN.get_or_init(|| {
        let known = (
            known(image, &CAN_SPRINT_IN_INTERIOR),
            known(image, &SHOP_SPEED_RESTRICTIONS),
        );
        for (flag, ok) in [
            (&CAN_SPRINT_IN_INTERIOR, known.0),
            (&SHOP_SPEED_RESTRICTIONS, known.1),
        ] {
            if !ok {
                tracing::warn!(
                    "sprint indoors: the game's flag table is not as expected for {}; left alone",
                    flag.name
                );
            }
        }
        known
    })
}

/// What to set, from what the ped has: `[can sprint in interior, shop speed restrictions]`,
/// `None` where the flag is as wanted already.
fn wanted(can_sprint: bool, shop_limit: bool) -> [Option<bool>; 2] {
    [(!can_sprint).then_some(true), shop_limit.then_some(false)]
}

/// Whether the flags are due for a check: the first time, every [`EVERY`], and at once for a
/// new ped.
fn due(last: Option<Instant>, now: Instant, ped_changed: bool) -> bool {
    ped_changed || last.is_none_or(|last| now.saturating_duration_since(last) >= EVERY)
}

/// The last check: when, and on which ped.
static LAST: Mutex<Option<(Instant, Value)>> = Mutex::new(None);

fn get(game: &Game, ped: &Value, flag: &Flag) -> Option<bool> {
    game.call("GET_PED_CONFIG_FLAG", &[ped.clone(), json!(flag.id)])?
        .first()?
        .as_bool()
}

fn set(game: &Game, ped: &Value, flag: &Flag, on: bool) {
    game.run(
        "SET_PED_CONFIG_FLAG",
        &[ped.clone(), json!(flag.id), json!(on)],
    );
}

/// Once a frame: keep the local player's ped free to sprint indoors and run in shops.
pub(crate) fn tick(game: &Game, in_world: bool, reading: Option<&Reading>) {
    let Some(reading) = reading.filter(|_| in_world) else {
        return;
    };
    let (sprint, shops) = flags(game.image());
    if !sprint && !shops {
        return;
    }
    let Ok(mut last) = LAST.lock() else { return };
    let now = Instant::now();
    let changed = last.as_ref().is_none_or(|(_, ped)| *ped != reading.ped);
    if !due(last.as_ref().map(|(at, _)| *at), now, changed) {
        return;
    }
    *last = Some((now, reading.ped.clone()));
    drop(last);
    let ped = &reading.ped;
    // A flag that could not be read is left as it is.
    let can_sprint = if sprint {
        get(game, ped, &CAN_SPRINT_IN_INTERIOR)
    } else {
        None
    };
    let shop_limit = if shops {
        get(game, ped, &SHOP_SPEED_RESTRICTIONS)
    } else {
        None
    };
    let [sprint_to, shops_to] = wanted(can_sprint.unwrap_or(true), shop_limit.unwrap_or(false));
    if let Some(on) = sprint_to {
        set(game, ped, &CAN_SPRINT_IN_INTERIOR, on);
    }
    if let Some(on) = shops_to {
        set(game, ped, &SHOP_SPEED_RESTRICTIONS, on);
    }
}

/// Free a stand-in of another player once, when it is made, so a player who sprints indoors is
/// not held to a walk in this game.
pub(crate) fn free(game: &Game, ped: &Value) {
    let (sprint, shops) = flags(game.image());
    if sprint {
        set(game, ped, &CAN_SPRINT_IN_INTERIOR, true);
    }
    if shops {
        set(game, ped, &SHOP_SPEED_RESTRICTIONS, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::natives::{self, Kind};

    /// The game's one-at-a-time hash of a name, as its table of flag names keeps it: the case
    /// as written.
    fn joaat(text: &str) -> u32 {
        let mut hash = 0u32;
        for byte in text.bytes() {
            hash = hash.wrapping_add(u32::from(byte));
            hash = hash.wrapping_add(hash << 10);
            hash ^= hash >> 6;
        }
        hash = hash.wrapping_add(hash << 3);
        hash ^= hash >> 11;
        hash.wrapping_add(hash << 15)
    }

    #[test]
    fn only_a_flag_not_as_wanted_is_set() {
        assert_eq!(wanted(true, false), [None, None]);
        assert_eq!(wanted(false, false), [Some(true), None]);
        assert_eq!(wanted(true, true), [None, Some(false)]);
        assert_eq!(wanted(false, true), [Some(true), Some(false)]);
    }

    #[test]
    fn the_flags_are_checked_four_times_a_second_and_at_once_for_a_new_ped() {
        let start = Instant::now();
        assert!(due(None, start, false));
        assert!(!due(Some(start), start, false));
        assert!(!due(Some(start), start + Duration::from_millis(249), false));
        assert!(due(Some(start), start + EVERY, false));
        assert!(due(Some(start), start + Duration::from_millis(10), true));
        // A clock read before the last check (another thread's) is not a reason to check.
        assert!(!due(Some(start + EVERY), start, false));
    }

    #[test]
    fn the_flag_records_are_the_names_hashes_and_ids() {
        // The hash is the case-kept one of the table of names (checked on a third flag).
        assert_eq!(joaat("PCF_InfiniteStamina"), 0xB8BC_3E42);
        for flag in [&CAN_SPRINT_IN_INTERIOR, &SHOP_SPEED_RESTRICTIONS] {
            assert_eq!(joaat(flag.name), flag.hash, "{}", flag.name);
            let mut record = [0u8; 12];
            record[..4].copy_from_slice(&flag.hash.to_le_bytes());
            record[4..8].copy_from_slice(&(flag.id as i32).to_le_bytes());
            assert!(record_matches(&record, flag));
            // Another value, another hash, or a non-zero tail: not the record.
            let mut other = record;
            other[4] ^= 1;
            assert!(!record_matches(&other, flag));
            let mut other = record;
            other[0] ^= 1;
            assert!(!record_matches(&other, flag));
            let mut other = record;
            other[8] = 1;
            assert!(!record_matches(&other, flag));
        }
    }

    #[test]
    fn the_flag_natives_take_a_ped_an_int_and_a_bool() {
        let table = natives::table();
        let get = table.find("GET_PED_CONFIG_FLAG").unwrap();
        let written: Vec<_> = get.parameters.iter().map(|p| p.written).collect();
        assert_eq!(written, ["Ped", "int"]);
        assert_eq!(get.result, Some(Kind::Bool));
        let set = table.find("SET_PED_CONFIG_FLAG").unwrap();
        let written: Vec<_> = set.parameters.iter().map(|p| p.written).collect();
        assert_eq!(written, ["Ped", "int", "BOOL"]);
    }
}
