// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Indexes the game bounds only from above, with a signed compare (`cmp index, count; jg` or
//! `jle`): a negative value passes the check and reaches before the array (or, where the game
//! widens it without its sign, gigabytes past it). Each is held to at least 0, or at least -1
//! where the game takes -1 as "none" before the check. The upper bound stays the game's own.
//! The evidence per native is in `docs/design/NATIVES-TRACED.md`, batch 44.

use super::Limit;

/// The least index of an array.
const FIRST: f64 = 0.0;

/// The value the Bink movie table's lookup `+0xDC57F0` takes as "no movie" before its check.
const NO_MOVIE: f64 = -1.0;

/// A limit of at least `least` on one parameter, with no upper bound of its own.
const fn at_least(native: &'static str, parameter: usize, least: f64, why: &'static str) -> Limit {
    Limit {
        native,
        parameter,
        minimum: Some(least),
        maximum: None,
        why,
    }
}

/// Audio flags: `+0x4C03EA0` refuses a flag above 0x54 with a signed compare, then `+0x48651F0`
/// changes bit `flag & 31` of the word at `+0x98 + (flag >> 5) * 4`.
const AUDIO: &str = "the game only checks that an audio flag is not too high, and writes the bit \
                     of a negative one far outside its flags";

/// A story character's stats: `+0x5CD0D30` (write) and `+0x5EBD4C0` (read) refuse a stat above
/// 0x24 with a signed compare, then reach `[stats + stat*4]` (`movsxd`).
const STAT: &str = "the game only checks that a stat is not too high, and reaches a negative one \
                    before its stats";

/// A ped's vitals and body part armour: `+0x2B84BA0` refuses an index above 5 with a signed
/// compare, then reads and changes the 24-byte entry at `+0x188 + index*24` (`movsxd`).
const VITAL: &str = "the game only checks that the index is not too high, and changes an entry \
                     before the array for a negative one";

/// Object fragments: `+0x4C20410` compares the index signed with the fragment count, then reads
/// the fragment at the low 16 bits of the index (-1 becomes 65535) and damages what it names.
const FRAGMENT: &str = "the game only checks that the fragment is below the object's count, and \
                        a negative one reads far past its fragments";

/// Watched script items: `+0x124C9C0` / `+0x11F96D0` refuse a slot above 9 with a signed
/// compare, then walk the 16-byte entry at `slot*16` (`movsxd`).
const WATCH: &str = "the game only checks that the slot is not too high, and walks an entry \
                     before its ten slots for a negative one";

/// Reads bounded the same way: inventory slots (`+0x3EABA50`, above 12), item shop overrides
/// (`+0x3E9B9E0`, the count at `+0x20`), SC inbox messages (`+0x4C1BF00`, the count at
/// `+0x10`), spawn point search results (`+0x3A927D0`), vehicle prop set scopes (`+0x4515FE0`,
/// above 7), list menu items (`+0x23AE550`) and train cars (`+0x3126900`).
const READ: &str = "the game only checks that the index is not too high, and reads before or \
                    far past its array for a negative one";

/// The Bink movie table: `+0xDC57F0` takes -1 as none and refuses above 7, then reads the table
/// with `movsxd`; values below -1 pass (as batch 39's three `_UPDATE_BINK_MOVIE_*` natives).
const BINK: &str = "the game reads the movie from a table and lets values below -1 through";

/// Every limit of this file.
pub const SIGNED_LIMITS: &[Limit] = &[
    at_least("SET_AUDIO_FLAG", 0, FIRST, AUDIO),
    at_least("_SET_CHARACTER_STAT_VALUE", 1, FIRST, STAT),
    at_least("_GET_CHARACTER_STAT_VALUE", 1, FIRST, STAT),
    at_least("VI_SET_PED_VITAL", 2, FIRST, VITAL),
    at_least("_FORCE_SET_PED_ARMOUR_ON_BODY_PART", 2, FIRST, VITAL),
    at_least("_DAMAGE_OBJECT_FRAGMENT_BY_INDEX", 1, FIRST, FRAGMENT),
    at_least("_START_WATCHING_SCRIPT_ITEM", 0, FIRST, WATCH),
    at_least("_STOP_WATCHING_SCRIPT_ITEM", 0, FIRST, WATCH),
    at_least("_INVENTORY_FIND_GUID_AT_SLOT", 1, FIRST, READ),
    at_least("_ITEMDATABASE_GET_ITEM_SHOP_OVERRIDE_INFO", 1, FIRST, READ),
    at_least("_SC_INBOX_RETRIEVE_MESSAGE_AT_INDEX", 1, FIRST, READ),
    at_least("SPAWNPOINTS_GET_SEARCH_RESULT", 0, FIRST, READ),
    at_least("_GET_VEHICLE_PROP_SET", 1, FIRST, READ),
    at_least("_GET_IS_UI_LIST_MENU_ITEM_ENABLED", 0, FIRST, READ),
    at_least(
        "_GET_TRAIN_MODEL_FROM_TRAIN_CONFIG_BY_CAR_INDEX",
        1,
        FIRST,
        READ,
    ),
    at_least("SET_BINK_MOVIE_AUDIO_FRONTEND", 0, NO_MOVIE, BINK),
    at_least("SET_BINK_MOVIE_TIME", 0, NO_MOVIE, BINK),
    at_least("SET_BINK_MOVIE_VOLUME", 0, NO_MOVIE, BINK),
    at_least("_ATTACH_BINK_MOVIE_TO_ENTITY", 0, NO_MOVIE, BINK),
    at_least(
        "_ATTACH_BINK_MOVIE_TO_ENTITY_RENDER_TARGET",
        0,
        NO_MOVIE,
        BINK,
    ),
    at_least("_GET_BINK_MOVIE_LOAD_STATE", 0, NO_MOVIE, BINK),
    at_least("_SET_ENTITY_BINK_MOVIE_AUDIO", 0, NO_MOVIE, BINK),
    at_least("PLAY_BINK_MOVIE", 0, NO_MOVIE, BINK),
    at_least("DRAW_BINK_MOVIE", 0, NO_MOVIE, BINK),
    at_least("STOP_BINK_MOVIE", 0, NO_MOVIE, BINK),
    at_least("_PAUSE_BINK_MOVIE", 0, NO_MOVIE, BINK),
    at_least("GET_CAM_SPLINE_NODE_PHASE", 0, NO_MOVIE, BINK),
];
