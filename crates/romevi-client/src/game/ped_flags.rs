// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The two ped config flags that hold a ped to a walk indoors: one that allows a sprint in an
//! interior, and one that keeps shops to a walk. Their ids are checked against the game's own
//! table of their names before anything is set: a flag whose record is not as expected is left
//! alone, and that is logged once. Sprint indoors (`crate::world::indoors`) keeps them on the
//! local player's ped, and other players' stand-ins get them once ([`free`]).

// The two flag ids are from "Sprint Indoors & Hotel Fast Travel" 1.0.1
// (https://gitlab.com/Derksniff/gta6-sprint-indoors-hotel-fast-travel, commit 1d09979).
// MIT, Copyright (c) 2026 Sprint Indoors & Hotel Fast Travel contributors; the notice is in
// `NOTICE.md`.

use std::sync::OnceLock;

use romevi_game::image::Image;
use serde_json::{Value, json};

use crate::game::{Game, native};

/// A ped config flag: where its record is in the game's table of their names
/// (`ePedScriptConfigFlags`, records of a case-kept joaat of the name, the value, and a zero),
/// the name's hash, and its id.
pub(crate) struct Flag {
    name: &'static str,
    offset: u64,
    hash: u32,
    id: i64,
}

/// `PCF_CanSprintInInterior`: kept on.
pub(crate) const CAN_SPRINT_IN_INTERIOR: Flag = Flag {
    name: "PCF_CanSprintInInterior",
    offset: 0x61F_1DB4,
    hash: 0x3651_C2F2,
    id: 535,
};

/// `PCF_EnableShopSpeedRestrictions`: kept off.
pub(crate) const SHOP_SPEED_RESTRICTIONS: Flag = Flag {
    name: "PCF_EnableShopSpeedRestrictions",
    offset: 0x61F_1C64,
    hash: 0x711A_97FB,
    id: 507,
};

/// A flag's record in the game: its name's hash, its id, then zero, four bytes each.
const RECORD_BYTES: usize = 12;

/// Whether a flag's 12-byte record is the one expected: its name's hash, its id, then zero.
fn record_matches(record: &[u8; RECORD_BYTES], flag: &Flag) -> bool {
    let word = |at: usize| {
        u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]])
    };
    word(0) == flag.hash && i64::from(word(4) as i32) == flag.id && word(8) == 0
}

fn known(image: &Image, flag: &Flag) -> bool {
    image
        .read::<RECORD_BYTES>(image.at(flag.offset))
        .is_some_and(|record| record_matches(&record, flag))
}

/// Whether each flag is as expected in this game, read once.
pub(crate) fn flags(image: &Image) -> (bool, bool) {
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

pub(crate) fn get(game: &Game, ped: &Value, flag: &Flag) -> Option<bool> {
    game.call(
        native!("GET_PED_CONFIG_FLAG"),
        &[ped.clone(), json!(flag.id)],
    )?
    .first()?
    .as_bool()
}

pub(crate) fn set(game: &Game, ped: &Value, flag: &Flag, on: bool) {
    game.run(
        native!("SET_PED_CONFIG_FLAG"),
        &[ped.clone(), json!(flag.id), json!(on)],
    );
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
    use romevi_natives::Kind;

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
        let table = romevi_natives::table();
        let get = table.find("GET_PED_CONFIG_FLAG").unwrap();
        let written: Vec<_> = get.parameters.iter().map(|p| p.written).collect();
        assert_eq!(written, ["Ped", "int"]);
        assert_eq!(get.result, Some(Kind::Bool));
        let set = table.find("SET_PED_CONFIG_FLAG").unwrap();
        let written: Vec<_> = set.parameters.iter().map(|p| p.written).collect();
        assert_eq!(written, ["Ped", "int", "BOOL"]);
    }
}
