// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each limit of the second index scan held (`docs/design/NATIVES-TRACED.md`, batches 42 and
//! 44): its native, parameter and bounds, refused one past each end and kept at each end, on the
//! server and again in the game; and the natives that scan refused.

use serde_json::json;

use crate::index_limit_tests::{given, named};
use crate::{ARRAY_LIMITS, Kind, Scratch, marshal, prepare};

/// `(native, parameter, least, most)` for every limit of the scan, in the table's order.
const HELD: &[(&str, &str, Option<f64>, Option<f64>)] = &[
    ("_ENABLE_FLOOR_OF_ELEVATOR", "floor", Some(0.0), Some(31.0)),
    ("_DISABLE_FLOOR_OF_ELEVATOR", "floor", Some(0.0), Some(31.0)),
    (
        "_SET_TAG_BIT_OF_LOCATION_GROUP",
        "tagBit",
        Some(0.0),
        Some(63.0),
    ),
    (
        "_CLEAR_TAG_BIT_OF_LOCATION_GROUP",
        "tagBit",
        Some(0.0),
        Some(63.0),
    ),
    (
        "_SET_SCRIPT_STATE_BIT_OF_COMPOUND",
        "bit",
        Some(0.0),
        Some(31.0),
    ),
    (
        "_IS_SCRIPT_STATE_BIT_OF_COMPOUND_SET",
        "i1",
        Some(0.0),
        Some(31.0),
    ),
    ("_SET_STATE_FLAG_OF_COMPOUND", "flag", Some(0.0), Some(31.0)),
    (
        "_IS_STATE_FLAG_OF_COMPOUND_SET",
        "i1",
        Some(0.0),
        Some(31.0),
    ),
    (
        "_SET_MAP_LOCATION_FLAG_OF_COMPOUND",
        "flagIndex",
        Some(0.0),
        Some(31.0),
    ),
    (
        "_SET_ATTRIBUTE_FLAG_OF_COMPOUND",
        "flag",
        Some(0.0),
        Some(31.0),
    ),
    (
        "_UI_PROMPT_SET_ATTRIBUTE",
        "attribute",
        Some(0.0),
        Some(127.0),
    ),
    ("_UI_PROMPT_SET_TYPE", "type", Some(0.0), Some(31.0)),
    (
        "_SET_PLAYER_ACTION_PROMPT_KIND_BLOCKED",
        "promptKind",
        Some(0.0),
        Some(31.0),
    ),
    (
        "_CLEAR_PLAYER_ACTION_PROMPT_KIND_BLOCKED",
        "promptKind",
        Some(0.0),
        Some(31.0),
    ),
    ("SET_PLAYER_CONTROL", "index", Some(0.0), Some(8.0)),
    (
        "_CLEAR_PLAYER_CHARACTER_STATE_REQUEST",
        "slot",
        Some(0.0),
        Some(8.0),
    ),
    (
        "_CLEAR_PLAYER_CHARACTER_STATE_REQUEST_FOR_ALL",
        "slot",
        Some(0.0),
        Some(8.0),
    ),
    (
        "_CLEAR_PLAYER_CHARACTER_STATE_REQUEST_SLOT",
        "slot",
        Some(0.0),
        Some(8.0),
    ),
    (
        "_DISABLE_VEHICLE_BEHAVIOUR_FLAG",
        "flag",
        Some(0.0),
        Some(31.0),
    ),
    ("_SET_SCRIPT_GLOBAL_FLAG", "flag", Some(0.0), Some(63.0)),
    ("_EVALUATE_EASING_CURVE", "curve", Some(0.0), Some(41.0)),
    (
        "_EVALUATE_EASING_CURVE_LERP",
        "curve",
        Some(0.0),
        Some(41.0),
    ),
    (
        "_EVALUATE_EASING_CURVE_MAP_RANGE",
        "curve",
        Some(0.0),
        Some(41.0),
    ),
    (
        "_QUEUE_BINK_MOVIE_DISPLAY_MEDIA",
        "i0",
        Some(0.0),
        Some(7.0),
    ),
    ("_RECORD_MESSAGE_HISTORY_ENTRY", "i1", Some(0.0), Some(49.0)),
    ("_ROPE_SET_LENGTH", "i2", Some(0.0), Some(1.0)),
    ("_SET_POOL_TABLE_BALL_OBJECT", "ball", Some(0.0), Some(15.0)),
    ("_SET_POOL_BALL_POSITION", "ball", Some(0.0), Some(15.0)),
    (
        "_CLEAR_GLOBAL_SCRIPT_SET",
        "scriptSet",
        Some(0.0),
        Some(6.0),
    ),
    (
        "_MARK_CONTENT_LOCATION_GROUP_FLAG",
        "flag",
        Some(0.0),
        Some(63.0),
    ),
    (
        "_UNMARK_CONTENT_LOCATION_GROUP_FLAG",
        "flag",
        Some(0.0),
        Some(63.0),
    ),
    (
        "_SET_ATMOSPHERE_TIMECYCLE_PARAM",
        "index",
        Some(0.0),
        Some(3.0),
    ),
];

/// Natives that write an entry of an array only known at run time at an index the resource
/// gives, with no check: no fixed limit holds them, so they are refused.
const REFUSED: &[&str] = &[
    "_SET_LIGHT_AREA_HEIGHT",
    "_SET_LIGHT_AREA_WIDTH",
    "_SET_LIGHT_COLOUR",
    "_SET_LIGHT_DIRECTION",
    "_SET_LIGHT_FALLOFF",
    "_SET_LIGHT_INTENSITY",
    "_SET_LIGHT_MOVING_SHADOWS",
    "_SET_LIGHT_POSITION",
    "_SET_LIGHT_SHADOWS_ENABLED",
    "_SET_LIGHT_TANGENT",
    "_SET_LIGHT_TYPE",
    "_SET_LIGHT_VISIBLE",
    "_SET_PRESET_INDEX_OF_LIGHT",
    "_SET_RECT_LIGHT_HORIZONTAL_ANGLE_LEFT",
    "_SET_RECT_LIGHT_HORIZONTAL_ANGLE_RIGHT",
    "_SET_RECT_LIGHT_VERTICAL_ANGLE_BOTTOM",
    "_SET_RECT_LIGHT_VERTICAL_ANGLE_TOP",
    "_SET_SPOT_LIGHT_INNER_ANGLE",
    "_SET_SPOT_LIGHT_OUTER_ANGLE",
    "SET_ANIM_FILTER",
    "_CLEAR_AMBIENT_SPAWN_GROUP_ENTRY",
];

#[test]
fn every_array_limit_is_held_where_the_game_s_code_puts_it() {
    assert_eq!(ARRAY_LIMITS.len(), HELD.len());
    for (limit, &(native, parameter, least, most)) in ARRAY_LIMITS.iter().zip(HELD) {
        assert_eq!(limit.native, native);
        let own = &named(native).parameters[limit.parameter];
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
fn a_value_past_either_end_of_an_array_is_refused_and_each_end_is_kept() {
    for limit in ARRAY_LIMITS {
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
fn the_run_time_array_writers_are_refused() {
    for name in REFUSED {
        assert!(named(name).refusal().is_some(), "{name}");
    }
}

/// Natives whose arguments are a script array (its address and its count side by side), which a
/// resource cannot build: the game reads as many elements as the count says from the address
/// (batch 45: `+0x3E9F2F0` reads the tag list of `_ITEMDATABASE_DOES_ITEM_HAVE_ANY_TAG`).
const SCRIPT_ARRAY_READERS: &[&str] = &["_ITEMDATABASE_DOES_ITEM_HAVE_ANY_TAG"];

#[test]
fn the_script_array_readers_are_refused() {
    for name in SCRIPT_ARRAY_READERS {
        assert!(named(name).refusal().is_some(), "{name}");
    }
}
