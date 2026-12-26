// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each index limit held: its native, parameter and bounds as read from the game's code
//! (`docs/design/NATIVES-TRACED.md`, batch 39), refused one past each end, kept at each end,
//! on the server and again in the game.

use serde_json::{Value, json};

use crate::{INDEX_LIMITS, Kind, Native, Scratch, marshal, prepare, table};

/// `(native, parameter, least, most)` for every index limit, in the table's order.
const HELD: &[(&str, &str, Option<f64>, Option<f64>)] = &[
    ("IS_SPECIAL_ABILITY_ACTIVE", "slot", Some(0.0), Some(1.0)),
    ("IS_SPECIAL_ABILITY_ENABLED", "slot", Some(0.0), Some(1.0)),
    ("VI_CHARGE_SPECIAL_ABILITY", "slot", Some(0.0), Some(1.0)),
    (
        "VI_FILL_PLAYER_SPECIAL_ABILITY_PART",
        "slot",
        Some(0.0),
        Some(1.0),
    ),
    (
        "VI_GET_PLAYER_SPECIAL_ABILITY_AMOUNT",
        "slot",
        Some(0.0),
        Some(1.0),
    ),
    (
        "VI_RESET_PLAYER_SPECIAL_ABILITY",
        "slot",
        Some(0.0),
        Some(1.0),
    ),
    (
        "_MODIFY_INFINITE_TRAIL_VISION",
        "slot",
        Some(0.0),
        Some(1.0),
    ),
    (
        "_SET_PLAYER_DEAD_EYE_AURA_BY_HASH",
        "slot",
        Some(0.0),
        Some(1.0),
    ),
    (
        "_SET_PLAYER_SPECIAL_ABILITY_METER",
        "slot",
        Some(0.0),
        Some(1.0),
    ),
    (
        "_SET_PLAYER_SPECIAL_ABILITY_PARAMS",
        "slot",
        Some(0.0),
        Some(1.0),
    ),
    (
        "_SPECIAL_ABILITY_SET_ACTIVATE",
        "slot",
        Some(0.0),
        Some(1.0),
    ),
    (
        "_SPECIAL_ABILITY_SET_DISABLED",
        "slot",
        Some(0.0),
        Some(1.0),
    ),
    (
        "_REGISTER_VEHICLE_STUCK_TIMEOUT",
        "timeoutIndex",
        Some(0.0),
        Some(3.0),
    ),
    (
        "_UNREGISTER_VEHICLE_STUCK_TIMEOUT",
        "timeoutIndex",
        Some(0.0),
        Some(3.0),
    ),
    ("_SET_EVENT_TRACKER_FOR_PED", "slot", Some(0.0), Some(3.0)),
    ("_EVENT_FLUSH_TRACKER_FOR_PED", "slot", Some(0.0), Some(3.0)),
    (
        "_DOES_EVENT_TRACKER_EXIST_FOR_PED",
        "slot",
        Some(0.0),
        Some(3.0),
    ),
    (
        "_EVENT_GET_TIME_SINCE_EVENT",
        "eventType",
        Some(0.0),
        Some(700.0),
    ),
    ("_EVENT_GET_TIME_SINCE_EVENT", "half", Some(0.0), Some(1.0)),
    ("_EVENT_GET_TIME_SINCE_EVENT", "slot", Some(0.0), Some(3.0)),
    (
        "_EVENT_GET_SOURCE_ENTITY_FROM_EVENT",
        "eventType",
        Some(0.0),
        Some(700.0),
    ),
    (
        "_EVENT_GET_SOURCE_ENTITY_FROM_EVENT",
        "half",
        Some(0.0),
        Some(1.0),
    ),
    (
        "_EVENT_GET_SOURCE_ENTITY_FROM_EVENT",
        "slot",
        Some(0.0),
        Some(3.0),
    ),
    (
        "_EVENT_HAS_PED_TRACKED_EVENT_WITHIN_TIME",
        "eventType",
        Some(0.0),
        Some(700.0),
    ),
    (
        "_EVENT_HAS_PED_TRACKED_EVENT_WITHIN_TIME",
        "half",
        Some(0.0),
        Some(1.0),
    ),
    ("_PED_SET_RECEIVED_EVENT", "event", Some(0.0), Some(291.0)),
    ("_GET_HAS_PED_EVENT_MEMORY", "event", Some(0.0), Some(116.0)),
    (
        "_GET_PED_HAS_EVENT_MEMORY_WITHIN_TIME",
        "event",
        Some(0.0),
        Some(116.0),
    ),
    ("_IS_AI_DECISION_FLAG_SET", "flag", Some(0.0), Some(127.0)),
    (
        "_SUPPRESS_PED_EVENT_TYPE",
        "eventType",
        Some(0.0),
        Some(127.0),
    ),
    (
        "_UNBLOCK_PED_EVENT_TYPE",
        "eventType",
        Some(0.0),
        Some(127.0),
    ),
    (
        "_SET_PED_MELEE_ACTION_DISABLE_FLAG",
        "flag",
        Some(0.0),
        Some(127.0),
    ),
    (
        "_CLEAR_PED_MELEE_ACTION_DISABLE_FLAG",
        "flag",
        Some(0.0),
        Some(127.0),
    ),
    (
        "SET_PED_TARGET_ACTION_DISABLE_FLAG",
        "flag",
        Some(0.0),
        Some(63.0),
    ),
    (
        "CLEAR_PED_TARGET_ACTION_DISABLE_FLAG",
        "flag",
        Some(0.0),
        Some(63.0),
    ),
    (
        "_SET_PED_MELEE_REACTION_FLAG",
        "flag",
        Some(0.0),
        Some(63.0),
    ),
    (
        "_CLEAR_PED_MELEE_RESPONSE_FLAG",
        "flag",
        Some(0.0),
        Some(63.0),
    ),
    ("_IS_PED_MELEE_FLAG_SET", "flag", Some(0.0), Some(63.0)),
    ("SET_PED_LASSO_HOGTIE_FLAG", "flagId", Some(0.0), Some(31.0)),
    (
        "_SET_BIT_IN_PED_HEALTH_CONFIG_FLAGS",
        "bit",
        Some(0.0),
        Some(31.0),
    ),
    (
        "_SET_AMBIENT_VEHICLE_BEHAVIOUR_FLAG",
        "flag",
        Some(0.0),
        Some(31.0),
    ),
    ("_CLEAR_ALLOW_VEHICLE_FLAG", "flag", Some(0.0), Some(31.0)),
    (
        "_SET_AMBIENT_VEHICLE_AI_FLAG",
        "flag",
        Some(0.0),
        Some(31.0),
    ),
    ("_CLEAR_AI_VEHICLE_FLAG", "flag", Some(0.0), Some(31.0)),
    ("_SET_EXTRA_OBJECT_FLAG", "flag", Some(0.0), Some(31.0)),
    ("_CLEAR_EXTRA_OBJECT_FLAG", "flag", Some(0.0), Some(31.0)),
    ("_SET_ENTITY_BEHAVIOUR_FLAG", "flag", Some(0.0), Some(31.0)),
    ("_SET_SPORTS_PED_FLAG", "flag", Some(0.0), Some(31.0)),
    ("_SET_PED_GAMEPLAY_FLAG", "flag", Some(0.0), Some(31.0)),
    ("_GET_PED_FLAG", "flag", Some(0.0), Some(31.0)),
    (
        "_SET_PED_GAMEPLAY_RESPONSE_FLAG",
        "flag",
        Some(0.0),
        Some(31.0),
    ),
    (
        "_GET_PED_GAMEPLAY_RESPONSE_FLAG",
        "flag",
        Some(0.0),
        Some(31.0),
    ),
    ("_HAS_PED_ROBBERY_SITE_FLAG", "flag", Some(0.0), Some(31.0)),
    ("_SET_SCENARIO_POINT_FLAG", "flag", Some(0.0), Some(255.0)),
    (
        "_IS_SCENARIO_POINT_FLAG_SET",
        "flag",
        Some(0.0),
        Some(255.0),
    ),
    ("_IS_SCENARIO_INFO_FLAG_SET", "flag", Some(0.0), Some(255.0)),
    ("SET_TRANSPORT_CONFIG_FLAG", "flagId", Some(0.0), Some(96.0)),
    (
        "IS_VEHICLE_WINDOW_INTACT",
        "windowIndex",
        Some(0.0),
        Some(11.0),
    ),
    (
        "REMOVE_VEHICLE_WINDOW",
        "windowIndex",
        Some(0.0),
        Some(11.0),
    ),
    ("ROLL_DOWN_WINDOW", "windowIndex", Some(0.0), Some(11.0)),
    ("ROLL_UP_WINDOW", "windowIndex", Some(0.0), Some(11.0)),
    ("SMASH_VEHICLE_WINDOW", "windowIndex", Some(0.0), Some(11.0)),
    (
        "_EJECT_VEHICLE_WINDOW",
        "windowIndex",
        Some(0.0),
        Some(11.0),
    ),
    ("IS_VEHICLE_TYRE_BURST", "wheelIndex", Some(0.0), Some(7.0)),
    ("SET_VEHICLE_TYRE_BURST", "wheelIndex", Some(0.0), Some(7.0)),
    ("SET_VEHICLE_TYRE_FIXED", "wheelIndex", Some(0.0), Some(7.0)),
    (
        "_SET_VEHICLE_TYRE_BULLETPROOF",
        "tyreIndex",
        Some(0.0),
        Some(7.0),
    ),
    ("GET_CURRENT_PED_WEAPON", "attachPoint", None, Some(63.0)),
    (
        "GET_CURRENT_PED_WEAPON_ENTITY_INDEX",
        "attachPoint",
        None,
        Some(63.0),
    ),
    (
        "_IS_PED_HOLDING_WEAPON_AT_ATTACH_POINT",
        "attachPoint",
        None,
        Some(63.0),
    ),
    (
        "_UPDATE_BINK_MOVIE_ON_ENTITY",
        "binkMovie",
        Some(-1.0),
        None,
    ),
    (
        "_UPDATE_BINK_MOVIE_ON_MAP_ENTITY",
        "binkMovie",
        Some(-1.0),
        None,
    ),
    ("_UPDATE_BINK_MOVIE_ON_MODEL", "binkMovie", Some(-1.0), None),
    (
        "_GET_MESSAGE_REQUEST_STATUS",
        "messageType",
        Some(0.0),
        Some(13.0),
    ),
    ("_QUATERNION_LOOK_AT", "forwardAxis", Some(0.0), Some(5.0)),
    ("_QUATERNION_LOOK_AT", "upAxis", Some(0.0), Some(5.0)),
    (
        "_QUATERNION_LOOK_AT_UP_FROM_QUATERNION",
        "forwardAxis",
        Some(0.0),
        Some(5.0),
    ),
    (
        "_QUATERNION_LOOK_AT_UP_FROM_QUATERNION",
        "quaternionAxis",
        Some(0.0),
        Some(5.0),
    ),
    (
        "_QUATERNION_LOOK_AT_UP_FROM_QUATERNION",
        "upAxis",
        Some(0.0),
        Some(5.0),
    ),
    ("SET_PED_INTO_VEHICLE", "seatIndex", Some(-2.0), Some(14.0)),
    ("RESET_PLAYER_INPUT_GAIT", "player", Some(0.0), Some(0.0)),
    (
        "_RESET_PLAYER_HEALTH_RECHARGE",
        "player",
        Some(0.0),
        Some(0.0),
    ),
    (
        "GET_PED_AS_GROUP_MEMBER",
        "memberNumber",
        Some(0.0),
        Some(18.0),
    ),
    (
        "_INVENTORY_GET_ASYNC_COLLECTION_STATE",
        "collection",
        Some(0.0),
        Some(14.0),
    ),
    (
        "_GET_STORED_MESSAGE_COUNT",
        "messageKind",
        Some(0.0),
        Some(5.0),
    ),
    (
        "_IS_STATE_FLAG_OF_CONTENT_LOCATION_SET",
        "stateFlag",
        Some(0.0),
        Some(31.0),
    ),
    (
        "_TRY_GET_SPAWN_POINT_FOR_GUID",
        "spawnType",
        Some(0.0),
        Some(31.0),
    ),
    (
        "_IS_PLAYER_TRANSIENT_FLAG_SET",
        "flag",
        Some(0.0),
        Some(63.0),
    ),
    (
        "_JUNCTION_GET_ENTRANCE_INFO",
        "entrance",
        Some(0.0),
        Some(22.0),
    ),
    (
        "_SET_MATERIAL_FILL_LEVEL_FOR_ENTITY",
        "expressionType",
        Some(0.0),
        Some(5.0),
    ),
    (
        "_SET_MATERIAL_VECTOR_FOR_ENTITY",
        "componentIndex",
        Some(0.0),
        Some(4.0),
    ),
    (
        "_GET_NUMBER_OF_BALLS_HIT_FIRST_BY_BALL",
        "ball",
        Some(0.0),
        Some(15.0),
    ),
    (
        "_GET_NUMBER_OF_BALL_CUSHION_HITS",
        "ball",
        Some(0.0),
        Some(15.0),
    ),
    (
        "_GET_NUMBER_OF_CUSHIONS_HIT_BEFORE_BALL_CONTACT",
        "ball",
        Some(0.0),
        Some(15.0),
    ),
    ("GET_ENTITY_VELOCITY", "boneIndex", Some(-1.0), Some(-1.0)),
    ("_ADD_MEMBER_TO_AI_GROUP", "slot", Some(-1.0), Some(-1.0)),
    ("_SET_TYRE_PRESET", "preset", Some(-1.0), Some(3.0)),
    ("_CREATE_KEY_SET", "count", Some(0.0), Some(32.0)),
];

/// Natives that change a ped's flag sets from a script array whose every element is used as an
/// unchecked bit index: no limit on one argument can hold them, so they are refused.
const REFUSED: &[&str] = &[
    "_CLEAR_PED_MELEE_ACTION_DISABLE_FLAGS",
    "_CLEAR_PED_TARGET_ACTION_DISABLE_MULTIPLE_FLAGS",
    "_SET_PED_TARGET_ACTION_DISABLE_MASK",
];

pub(crate) fn named(name: &str) -> &'static Native {
    table().find(name).unwrap_or_else(|| panic!("{name}"))
}

/// Arguments up to and including parameter `at`, which is `value`; the rest left off.
pub(crate) fn given(native: &Native, at: usize, value: f64) -> Vec<Value> {
    native.parameters[..=at]
        .iter()
        .enumerate()
        .map(|(index, parameter)| match parameter.kind {
            _ if index == at => json!(value),
            kind => plain(kind),
        })
        .collect()
}

/// Every argument of `native` at a plain value of its kind.
pub(crate) fn plain_arguments(native: &Native) -> Vec<Value> {
    native.parameters.iter().map(|p| plain(p.kind)).collect()
}

/// A plain value of `kind`: nil for handles and buffers, zero or empty for the rest.
fn plain(kind: Kind) -> Value {
    match kind {
        Kind::Guid | Kind::Pointer(_) => Value::Null,
        Kind::Vector => json!({"x": 0, "y": 0, "z": 0}),
        Kind::Bool => json!(false),
        Kind::Text | Kind::ScriptString => json!(""),
        Kind::Float => json!(0.0),
        _ => json!(0),
    }
}

#[test]
fn every_index_limit_is_held_where_the_game_s_code_puts_it() {
    assert_eq!(INDEX_LIMITS.len(), HELD.len());
    for (limit, &(native, parameter, least, most)) in INDEX_LIMITS.iter().zip(HELD) {
        assert_eq!(limit.native, native);
        let found = named(native);
        let own = &found.parameters[limit.parameter];
        assert_eq!(own.name, parameter, "{native}");
        assert_eq!(
            own.kind,
            Kind::Int32,
            "{native}.{parameter}: a whole number"
        );
        assert_eq!((limit.minimum, limit.maximum), (least, most), "{native}");
    }
}

#[test]
fn a_value_past_either_end_is_refused_and_each_end_is_kept() {
    for limit in INDEX_LIMITS {
        let native = named(limit.native);
        let at = limit.parameter;
        let ends = [
            limit.minimum.map(|least| (least, least - 1.0)),
            limit.maximum.map(|most| (most, most + 1.0)),
        ];
        for (kept, past) in ends.into_iter().flatten() {
            assert!(
                prepare(native, &given(native, at, kept)).is_ok(),
                "{} {kept}",
                limit.native
            );
            let error = prepare(native, &given(native, at, past)).unwrap_err();
            assert!(
                error.contains("may not be"),
                "{} {past}: {error}",
                limit.native
            );
            // The game refuses what a forged wire gives, too.
            let mut wire = prepare(native, &given(native, at, kept)).unwrap();
            wire[at] = json!(past);
            let mut scratch = Scratch::heap(native.scratch_bytes());
            assert!(
                marshal(native, &wire, &mut scratch).is_err(),
                "{} {past}",
                limit.native
            );
        }
    }
}

#[test]
fn the_flag_array_natives_are_refused_and_the_stuck_timeouts_run() {
    for name in REFUSED {
        assert!(named(name).refusal().is_some(), "{name}");
    }
    for name in [
        "_REGISTER_VEHICLE_STUCK_TIMEOUT",
        "_UNREGISTER_VEHICLE_STUCK_TIMEOUT",
    ] {
        assert!(named(name).refusal().is_none(), "{name}");
    }
}

#[test]
fn the_reference_note_names_every_limited_parameter() {
    let native = named("_EVENT_GET_TIME_SINCE_EVENT");
    let note = native.limit_note().unwrap();
    for part in [
        "`eventType` less than 0 or more than 700",
        "`half` less than 0 or more than 1",
        "`slot` less than 0 or more than 3",
    ] {
        assert!(note.contains(part), "{note}");
    }
}

#[test]
fn a_dirt_level_is_held_to_what_the_game_takes() {
    // `+0x5E8B733` ignores a level below 0.0 or above 1.0 (batch 54).
    let native = named("SET_VEHICLE_DIRT_LEVEL");
    assert_eq!(native.parameters[1].name, "dirtLevel");
    for kept in [0.0, 0.5, 1.0] {
        assert!(prepare(native, &given(native, 1, kept)).is_ok(), "{kept}");
    }
    for past in [-0.5, 1.5, 15.0] {
        let error = prepare(native, &given(native, 1, past)).unwrap_err();
        assert!(error.contains("may not be"), "{past}: {error}");
    }
    assert!(native.limit_note().unwrap().contains("`dirtLevel`"));
}
