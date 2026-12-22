// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Indexes a native hands to the game unchecked: a slot, a flag or a table entry that the game
//! uses to reach into a fixed array or bit set of its own with no compare before it. A value past
//! the end would make the game write, read or call through memory the resource chooses, so each
//! is held to the array's real size, read from the game's own code (a range check elsewhere, the
//! code that clears the whole array, or the next field of the same object). The evidence per
//! family is in `docs/design/NATIVES-TRACED.md`, batch 39.

use super::Limit;

/// A limit from 0 to `count - 1` on one parameter.
pub(super) const fn index(
    native: &'static str,
    parameter: usize,
    count: f64,
    why: &'static str,
) -> Limit {
    Limit {
        native,
        parameter,
        minimum: Some(0.0),
        maximum: Some(count - 1.0),
        why,
    }
}

/// A ped's special ability slots: `+0x2D9F1A2` refuses a slot above 1 before it fills the
/// two-entry array at `+0x70` of the ability component (`+0x504FD60`); the other natives read
/// the slot's object from that array and call it with no check.
const ABILITY_SLOTS: f64 = 2.0;
const ABILITY: &str = "a ped has two special ability slots, and the game calls the ability it \
                       finds in the one given without checking it";

/// A vehicle's stuck timeouts: `_UNREGISTER_ALL_VEHICLE_STUCK_TIMEOUTS` clears the whole array at
/// `+0x230` with one 16-byte store (`+0x4A98F6D`).
const STUCK_TIMEOUTS: f64 = 4.0;
const STUCK: &str = "a vehicle keeps four stuck timeouts, and the game writes the one given \
                     without checking it";

/// A ped's event trackers: the slots at `+0xBF0` of the event component, copied whole as one
/// 32-byte block (`+0x271498A`).
const EVENT_TRACKERS: f64 = 4.0;
const TRACKER: &str = "a ped keeps four event trackers, and the game reads the one given \
                       without checking it";

/// Event types in a tracker: `+0x1BA8DC4` fills 701 entries of 20 bytes in each half of the
/// record, and `+0x271A260` reads `half * 0x36D0 + type * 20 + 4` with no check.
const TRACKED_EVENTS: f64 = 701.0;
const TRACKER_HALVES: f64 = 2.0;
const TRACKED: &str = "a tracker keeps 701 event types in each of its two tables, and the game \
                       reads the one given without checking it";

/// Received event types: `_GET_HAS_PED_RECEIVED_EVENT` refuses an event above `0x123`
/// (`+0x4BEB42E`) before it reads the array at `+0x10` that the setter writes (`+0x5478AF2`).
const RECEIVED_EVENTS: f64 = 292.0;
const RECEIVED: &str = "a ped keeps 292 received event types, and the game writes the one given \
                        without checking it";

/// Event memory: 12-byte entries at `+0x4D0` of the same component, whose next field is at
/// `+0xA50`.
const EVENT_MEMORIES: f64 = 117.0;
const MEMORY: &str = "a ped's event memory holds at most 117 event types, and the game reads \
                      the one given without checking it";

/// Event type sets the game builds on its stack: 16 bytes zeroed at `[rsp + 0x20]`.
const STACK_EVENT_BITS: f64 = 128.0;
const STACK: &str = "the game sets the bit given in a 128-bit set on its own stack without \
                     checking it";

/// Melee action disable flags at `+0x610` of the melee component, up to the next set at `+0x620`.
const MELEE_ACTION_BITS: f64 = 128.0;
/// Target action disable flags at `+0x620`, up to the next set at `+0x628`.
const TARGET_ACTION_BITS: f64 = 64.0;
/// Melee reaction flags at `+0x628`, up to the next set at `+0x630`.
const MELEE_FLAG_BITS: f64 = 64.0;
const MELEE: &str = "the ped's flag set ends there, and the game changes the bit given without \
                     checking it";

/// Flag sets of one 32-bit word: the game reads or clears the word whole and the next field
/// follows it (hogtie `+0x162C`, health config `+0x1C4`, ambient vehicle `+4`/`+8`, extra object
/// entries `+0x18`, entity behaviour `+0x10`, sports ped `+0x5C`, ped gameplay `+0x2F0`/`+0x2F4`,
/// gameplay responses `+0x2F8`/`+0x2FC`, robbery sites `+0x18`).
const WORD_BITS: f64 = 32.0;
const WORD: &str = "the flags are one 32-bit word, and the game reaches the bit given without \
                    checking it";

/// Scenario point flags at `+0x50` (next field `+0x70`) and scenario info flags at `+0x28` (next
/// field `+0x48`).
const SCENARIO_BITS: f64 = 256.0;
const SCENARIO: &str = "the scenario's flag set ends there, and the game reaches the bit given \
                        without checking it";

/// Transport config flags: `GET_TRANSPORT_CONFIG_FLAG` refuses a flag above `0x60`
/// (`+0x5E8FE77`) before reading the same set at `+0x10`.
const TRANSPORT_FLAGS: f64 = 97.0;
const TRANSPORT: &str = "a transport has 97 config flags, and the game writes the one given \
                         without checking it";

/// Vehicle windows: the table of window bones at `+0x66CEA70` has 12 entries.
const WINDOWS: f64 = 12.0;
const WINDOW: &str = "a vehicle has 12 windows, and the game reads the window's bone from a \
                      table without checking the index";

/// A vehicle's wheels: the wheel is taken as a byte and indexes the eight bone ids at
/// `+0x66CEA50` with no compare (`+0x4AA6BD9` for the burst test, `+0x4A9BE67` and `+0x4A9BDC0`
/// for the setters, batch 54).
const WHEELS: f64 = 8.0;
const WHEEL: &str = "a vehicle has eight wheels, and the game reads the wheel's bone from a \
                     table of eight without checking it";

/// Weapon attach points: the game checks the point against the 64-bit mask `0x60F`, a check
/// that wraps past 63 and then lets the point index a table and follow what it finds.
const ATTACH_POINT_LAST: f64 = 63.0;
const ATTACH: &str = "the game's check of the attach point wraps past 63, and the point then \
                      indexes a table unchecked";

/// Bink movies: `+0xDC57F0` refuses above 7 and takes -1 as none, but lets lower values through.
const NO_MOVIE: f64 = -1.0;
const BINK: &str = "the game reads the movie from a table and lets values below -1 through";

/// HUD message types: the message store (`+0x1390610`) keeps two dword arrays per type, at
/// `+0x250` and `+0x288`, and `+0x1390620` reads both at the type given with no check. The
/// first array ends where the second begins: 14 types (the `_PLAY_HUD_MESSAGE_NN` natives use
/// 0 to 12).
const MESSAGE_TYPES: f64 = 14.0;
const MESSAGE: &str = "the game keeps 14 HUD message types, and reads the one given without \
                       checking it";

/// Axes of the look-at natives: `+0x540E340` and `+0x540E410` read a 16-byte vector from the
/// six-entry table at `+0x6727B70` (+X, +Y, +Z, -X, -Y, -Z) at the byte given, with no check.
const AXES: f64 = 6.0;
const AXIS: &str = "the game reads the axis from a table of six without checking it";

/// A vehicle's seats as scripts number them: -2 (any free seat), -1 (the driver's) and the
/// passengers' from 0. The seat component keeps sixteen (`+0x84 + seat * 4`, the driver's
/// first), so the last is 14; `SET_PED_INTO_VEHICLE`'s worker (`+0x4C03030`) turns the number
/// into a slot (`lea eax,[rdi+1]`) and checks it against the vehicle's own count only after it
/// has looked the seat component up.
const FIRST_SEAT: f64 = -2.0;
const LAST_SEAT: f64 = 14.0;
const SEAT: &str = "the game has seats -2 to 14";

/// The kinds a spawn point can have: `_TRY_GET_SPAWN_POINT_FOR_GUID` (`+0x1FC5960`) looks the
/// kind up as a bit of three 32-bit masks in each point's record, without a check.
const SPAWN_KINDS: f64 = 96.0;
const SPAWN_KIND: &str = "a spawn point has 96 kinds, and the game doesn't check the one given";

/// The entries `_CREATE_KEY_SET` finds in the buffer a native gets (`OUT_BYTES`): 0x10 bytes each
/// (`+0xD6A0D0`), so 0 to 32 of them.
const KEY_SET_COUNTS: f64 = 33.0;
const KEY_SET: &str = "the game reads 16 bytes for each entry, and a buffer has room for 32";

/// The looks an entity's drawn part names after its first: `_SET_MATERIAL_VECTOR_FOR_ENTITY`
/// reads the byte at `+0x19` plus the index of a set of six (`+0x18` is the first, the sets
/// follow each other, `+0x3C24930`) and follows the pointer it finds with it.
const LOOKS_AFTER_FIRST: f64 = 5.0;
const LOOK: &str = "an entity names five looks beside its first, and the game follows the one \
                    given without checking it";

/// Every index limit.
pub const INDEX_LIMITS: &[Limit] = &[
    index("IS_SPECIAL_ABILITY_ACTIVE", 1, ABILITY_SLOTS, ABILITY),
    index("IS_SPECIAL_ABILITY_ENABLED", 1, ABILITY_SLOTS, ABILITY),
    index("VI_CHARGE_SPECIAL_ABILITY", 1, ABILITY_SLOTS, ABILITY),
    index(
        "VI_FILL_PLAYER_SPECIAL_ABILITY_PART",
        1,
        ABILITY_SLOTS,
        ABILITY,
    ),
    index(
        "VI_GET_PLAYER_SPECIAL_ABILITY_AMOUNT",
        1,
        ABILITY_SLOTS,
        ABILITY,
    ),
    index("VI_RESET_PLAYER_SPECIAL_ABILITY", 1, ABILITY_SLOTS, ABILITY),
    index("_MODIFY_INFINITE_TRAIL_VISION", 1, ABILITY_SLOTS, ABILITY),
    index(
        "_SET_PLAYER_DEAD_EYE_AURA_BY_HASH",
        1,
        ABILITY_SLOTS,
        ABILITY,
    ),
    index(
        "_SET_PLAYER_SPECIAL_ABILITY_METER",
        1,
        ABILITY_SLOTS,
        ABILITY,
    ),
    index(
        "_SET_PLAYER_SPECIAL_ABILITY_PARAMS",
        1,
        ABILITY_SLOTS,
        ABILITY,
    ),
    index("_SPECIAL_ABILITY_SET_ACTIVATE", 1, ABILITY_SLOTS, ABILITY),
    index("_SPECIAL_ABILITY_SET_DISABLED", 1, ABILITY_SLOTS, ABILITY),
    index("_REGISTER_VEHICLE_STUCK_TIMEOUT", 1, STUCK_TIMEOUTS, STUCK),
    index(
        "_UNREGISTER_VEHICLE_STUCK_TIMEOUT",
        1,
        STUCK_TIMEOUTS,
        STUCK,
    ),
    index("_SET_EVENT_TRACKER_FOR_PED", 2, EVENT_TRACKERS, TRACKER),
    index("_EVENT_FLUSH_TRACKER_FOR_PED", 1, EVENT_TRACKERS, TRACKER),
    index(
        "_DOES_EVENT_TRACKER_EXIST_FOR_PED",
        1,
        EVENT_TRACKERS,
        TRACKER,
    ),
    index("_EVENT_GET_TIME_SINCE_EVENT", 1, TRACKED_EVENTS, TRACKED),
    index("_EVENT_GET_TIME_SINCE_EVENT", 2, TRACKER_HALVES, TRACKED),
    index("_EVENT_GET_TIME_SINCE_EVENT", 3, EVENT_TRACKERS, TRACKER),
    index(
        "_EVENT_GET_SOURCE_ENTITY_FROM_EVENT",
        1,
        TRACKED_EVENTS,
        TRACKED,
    ),
    index(
        "_EVENT_GET_SOURCE_ENTITY_FROM_EVENT",
        2,
        TRACKER_HALVES,
        TRACKED,
    ),
    index(
        "_EVENT_GET_SOURCE_ENTITY_FROM_EVENT",
        3,
        EVENT_TRACKERS,
        TRACKER,
    ),
    index(
        "_EVENT_HAS_PED_TRACKED_EVENT_WITHIN_TIME",
        1,
        TRACKED_EVENTS,
        TRACKED,
    ),
    index(
        "_EVENT_HAS_PED_TRACKED_EVENT_WITHIN_TIME",
        3,
        TRACKER_HALVES,
        TRACKED,
    ),
    index("_PED_SET_RECEIVED_EVENT", 1, RECEIVED_EVENTS, RECEIVED),
    index("_GET_HAS_PED_EVENT_MEMORY", 1, EVENT_MEMORIES, MEMORY),
    index(
        "_GET_PED_HAS_EVENT_MEMORY_WITHIN_TIME",
        1,
        EVENT_MEMORIES,
        MEMORY,
    ),
    index("_IS_AI_DECISION_FLAG_SET", 1, STACK_EVENT_BITS, STACK),
    index("_SUPPRESS_PED_EVENT_TYPE", 1, STACK_EVENT_BITS, STACK),
    index("_UNBLOCK_PED_EVENT_TYPE", 1, STACK_EVENT_BITS, STACK),
    index(
        "_SET_PED_MELEE_ACTION_DISABLE_FLAG",
        1,
        MELEE_ACTION_BITS,
        MELEE,
    ),
    index(
        "_CLEAR_PED_MELEE_ACTION_DISABLE_FLAG",
        1,
        MELEE_ACTION_BITS,
        MELEE,
    ),
    index(
        "SET_PED_TARGET_ACTION_DISABLE_FLAG",
        1,
        TARGET_ACTION_BITS,
        MELEE,
    ),
    index(
        "CLEAR_PED_TARGET_ACTION_DISABLE_FLAG",
        1,
        TARGET_ACTION_BITS,
        MELEE,
    ),
    index("_SET_PED_MELEE_REACTION_FLAG", 1, MELEE_FLAG_BITS, MELEE),
    index("_CLEAR_PED_MELEE_RESPONSE_FLAG", 1, MELEE_FLAG_BITS, MELEE),
    index("_IS_PED_MELEE_FLAG_SET", 1, MELEE_FLAG_BITS, MELEE),
    index("SET_PED_LASSO_HOGTIE_FLAG", 1, WORD_BITS, WORD),
    index("_SET_BIT_IN_PED_HEALTH_CONFIG_FLAGS", 1, WORD_BITS, WORD),
    index("_SET_AMBIENT_VEHICLE_BEHAVIOUR_FLAG", 1, WORD_BITS, WORD),
    index("_CLEAR_ALLOW_VEHICLE_FLAG", 1, WORD_BITS, WORD),
    index("_SET_AMBIENT_VEHICLE_AI_FLAG", 1, WORD_BITS, WORD),
    index("_CLEAR_AI_VEHICLE_FLAG", 1, WORD_BITS, WORD),
    index("_SET_EXTRA_OBJECT_FLAG", 1, WORD_BITS, WORD),
    index("_CLEAR_EXTRA_OBJECT_FLAG", 1, WORD_BITS, WORD),
    index("_SET_ENTITY_BEHAVIOUR_FLAG", 1, WORD_BITS, WORD),
    index("_SET_SPORTS_PED_FLAG", 1, WORD_BITS, WORD),
    index("_SET_PED_GAMEPLAY_FLAG", 1, WORD_BITS, WORD),
    index("_GET_PED_FLAG", 1, WORD_BITS, WORD),
    index("_SET_PED_GAMEPLAY_RESPONSE_FLAG", 1, WORD_BITS, WORD),
    index("_GET_PED_GAMEPLAY_RESPONSE_FLAG", 1, WORD_BITS, WORD),
    index("_HAS_PED_ROBBERY_SITE_FLAG", 2, WORD_BITS, WORD),
    index("_SET_SCENARIO_POINT_FLAG", 1, SCENARIO_BITS, SCENARIO),
    index("_IS_SCENARIO_POINT_FLAG_SET", 1, SCENARIO_BITS, SCENARIO),
    index("_IS_SCENARIO_INFO_FLAG_SET", 1, SCENARIO_BITS, SCENARIO),
    index("SET_TRANSPORT_CONFIG_FLAG", 1, TRANSPORT_FLAGS, TRANSPORT),
    index("IS_VEHICLE_WINDOW_INTACT", 1, WINDOWS, WINDOW),
    index("REMOVE_VEHICLE_WINDOW", 1, WINDOWS, WINDOW),
    index("ROLL_DOWN_WINDOW", 1, WINDOWS, WINDOW),
    index("ROLL_UP_WINDOW", 1, WINDOWS, WINDOW),
    index("SMASH_VEHICLE_WINDOW", 1, WINDOWS, WINDOW),
    index("_EJECT_VEHICLE_WINDOW", 1, WINDOWS, WINDOW),
    index("IS_VEHICLE_TYRE_BURST", 1, WHEELS, WHEEL),
    index("SET_VEHICLE_TYRE_BURST", 1, WHEELS, WHEEL),
    index("SET_VEHICLE_TYRE_FIXED", 1, WHEELS, WHEEL),
    Limit {
        native: "GET_CURRENT_PED_WEAPON",
        parameter: 2,
        minimum: None,
        maximum: Some(ATTACH_POINT_LAST),
        why: ATTACH,
    },
    Limit {
        native: "GET_CURRENT_PED_WEAPON_ENTITY_INDEX",
        parameter: 1,
        minimum: None,
        maximum: Some(ATTACH_POINT_LAST),
        why: ATTACH,
    },
    Limit {
        native: "_IS_PED_HOLDING_WEAPON_AT_ATTACH_POINT",
        parameter: 1,
        minimum: None,
        maximum: Some(ATTACH_POINT_LAST),
        why: ATTACH,
    },
    Limit {
        native: "_UPDATE_BINK_MOVIE_ON_ENTITY",
        parameter: 2,
        minimum: Some(NO_MOVIE),
        maximum: None,
        why: BINK,
    },
    Limit {
        native: "_UPDATE_BINK_MOVIE_ON_MAP_ENTITY",
        parameter: 2,
        minimum: Some(NO_MOVIE),
        maximum: None,
        why: BINK,
    },
    Limit {
        native: "_UPDATE_BINK_MOVIE_ON_MODEL",
        parameter: 2,
        minimum: Some(NO_MOVIE),
        maximum: None,
        why: BINK,
    },
    index("_GET_MESSAGE_REQUEST_STATUS", 0, MESSAGE_TYPES, MESSAGE),
    index("_QUATERNION_LOOK_AT", 2, AXES, AXIS),
    index("_QUATERNION_LOOK_AT", 3, AXES, AXIS),
    index("_QUATERNION_LOOK_AT_UP_FROM_QUATERNION", 3, AXES, AXIS),
    index("_QUATERNION_LOOK_AT_UP_FROM_QUATERNION", 4, AXES, AXIS),
    index("_QUATERNION_LOOK_AT_UP_FROM_QUATERNION", 5, AXES, AXIS),
    Limit {
        native: "SET_PED_INTO_VEHICLE",
        parameter: 2,
        minimum: Some(FIRST_SEAT),
        maximum: Some(LAST_SEAT),
        why: SEAT,
    },
    index(
        "_SET_MATERIAL_VECTOR_FOR_ENTITY",
        1,
        LOOKS_AFTER_FIRST,
        LOOK,
    ),
    index("_TRY_GET_SPAWN_POINT_FOR_GUID", 1, SPAWN_KINDS, SPAWN_KIND),
    index("_CREATE_KEY_SET", 1, KEY_SET_COUNTS, KEY_SET),
];
