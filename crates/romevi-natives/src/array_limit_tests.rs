// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each limit of the second index scan held (`docs/design/NATIVES-TRACED.md`, batches 42 and
//! 44): its native, parameter and bounds, refused one past each end and kept at each end, on the
//! server and again in the game; and the natives that scan refused.

use serde_json::json;

use crate::index_limit_tests::{given, named, plain_arguments};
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
        "flag",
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
    (
        "ATTACH_ENTITY_TO_ENTITY",
        "rotationOrder",
        Some(0.0),
        Some(5.0),
    ),
    (
        "_ATTACH_VOLUME_TO_ENTITY",
        "rotationOrder",
        Some(0.0),
        Some(5.0),
    ),
    (
        "CREATE_PICKUP_ROTATE",
        "rotationOrder",
        Some(0.0),
        Some(5.0),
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

/// Natives that take the script machine's array object itself through a pointer (batch 46): the
/// game reads its item count at `+0x08`, its item size at `+0x10` and the items from `+0x28`,
/// all of them as the buffer says, so a resource's buffer would choose how far the game reads.
const SCRIPT_ARRAY_OBJECT_READERS: &[&str] = &[
    "DATABINDING_ADD_DATA_BOOL_FROM_PATH",
    "REQUEST_STREAMED_TEXTURE_DICT",
    "_ADD_BLACKBOARD_DATA_ARRAY",
    "_ADD_SCRIPT_AREA_LINKS",
    "_ARE_PED_MELEE_ACTION_DISABLE_FLAGS_SET",
    "_ARE_PED_TARGET_ACTION_DISABLE_FLAGS_SET",
    "_BAKE_VEHICLE_SETUP_FROM_DATA",
    "_CREATE_LOCALIZED_TEXT_WITH_ARGS",
    "_DATABINDING_ADD_DATA_CONTAINER_FROM_PATH_BY_HASH",
    "_DOES_VEHICLE_HAVE_ALL_TAGS",
    "_DOES_VEHICLE_HAVE_ANY_TAG",
    "_DOES_VEHICLE_MODEL_HAVE_ALL_TAGS",
    "_DOES_VOLUME_EXIST_IN_AREA",
    "_ENABLE_PED_CONVERSE_ALLOWED_AREAS",
    "_ENABLE_PED_CONVERSE_ALLOWED_VOLUMES",
    "_ENABLE_PED_CONVERSE_BLOCKED_AREAS",
    "_ENABLE_PED_CONVERSE_BLOCKED_VOLUMES",
    "_GET_MAX_AMMO_IN_CLIP_WITH_COMPONENTS",
    "_GET_MOD_ITEMS_FOR_SLOT",
    "_GET_PRESET_MODELS_WITH_ALL_TAGS",
    "_INVENTORY_LOOKUP_ITEMS_ASYNC",
    "_ITEMDATABASE_GET_BUNDLE_ITEM_COUNT",
    "_ITEMDATABASE_GET_BUNDLE_ITEM_INFO",
    "_LINK_ENTITIES_TO_ROBBERY_SITE",
    "_PREFETCH_STREAMING_ASSETS",
    "_REGISTER_MODELS_LOADED_CALLBACK",
    "_REMOVE_WEAPON_OBJECT_COMPONENTS",
    "_REQUEST_PED_ATTACH_SLOT_PROPS_VISIBILITY",
    "_REQUEST_TEXTURE_DICTS_ASYNC",
    "_RESET_ATTACH_SLOT_PROPS_VISIBILITY",
    "_RESET_CARRIABLE_PROPS_VISIBILITY",
    "_RESET_SPECIFIC_PERSCHAR_DIRT_ZONES",
    "_RESOLVE_OUTFIT_COLLECTION_FROM_PED",
    "_SC_INBOX_MARK_MESSAGES",
    "_SET_EFFECTS_PREVIEW_FOR_ITEMS",
    "_SET_PED_MELEE_ACTION_DISABLE_MASK",
    "_SET_VEHICLE_TYPES_SUPPRESSED",
    "_TRIGGER_ROBBERY_ALERT_PEDS",
    "_TRY_GET_MATCHING_DISPLAY_MEDIA_WITH_FILTER",
];

#[test]
fn the_script_array_object_readers_are_refused() {
    for name in SCRIPT_ARRAY_OBJECT_READERS {
        assert!(named(name).refusal().is_some(), "{name}");
    }
}

/// Natives refused to resources only (flag `framework-only`): the framework calls them on its
/// raw path with cells it lays out. `_ADD_WEAPON_OBJECT_COMPONENTS` reads a script array object
/// through `components` (batch 46) and is how the framework puts components on weapon objects.
/// In table order. `_CREATE_MARKER` (batch 53): the game reads the type of the object in its
/// buffer, so a zeroed one faults; the framework lays the object out itself. The script thread
/// natives: a resource's call runs on the framework's own script thread, so the "this script"
/// ones would change the framework's thread, and ending or asking a thread to exit could end
/// the framework's thread or the game's own scripts; the framework calls the ones it needs
/// through its own catalogue.
const FRAMEWORK_ONLY: &[&str] = &[
    "_CREATE_MARKER",
    "NETWORK_SET_SCRIPT_IS_SAFE_FOR_NETWORK_GAME",
    "SET_THIS_SCRIPT_CAN_BE_PAUSED",
    "TERMINATE_THREAD",
    "_REQUEST_THREAD_EXIT",
    "SET_THIS_THREAD_PRIORITY",
    "_ADD_WEAPON_OBJECT_COMPONENTS",
];

#[test]
fn a_framework_only_native_is_refused_to_resources_but_not_to_the_framework() {
    let table = crate::table();
    for name in FRAMEWORK_ONLY {
        let native = named(name);
        assert!(native.framework_only, "{name}");
        assert!(native.refusal().is_some(), "{name}");
        assert_eq!(native.framework_refusal(), None, "{name}");
        // Every resource path refuses it: the server's call by domain, its preparation, and
        // the game's layout of a forged wire.
        let domain = crate::domain_name(native.namespace);
        assert!(table.callable(&domain, name).is_err(), "{name}");
        assert!(prepare(native, &[json!(1), json!(2)]).is_err(), "{name}");
        let mut scratch = Scratch::heap(native.scratch_bytes());
        assert!(
            marshal(native, &[json!(1), json!(2)], &mut scratch).is_err(),
            "{name}"
        );
    }
    // No other row carries the flag unnoticed.
    let flagged: Vec<&str> = table
        .all()
        .iter()
        .filter(|native| native.framework_only)
        .map(|native| native.name)
        .collect();
    assert_eq!(flagged, FRAMEWORK_ONLY);
}

/// One-cell values the game reads or writes through (batch 52, `docs/design/NATIVES-TRACED.md`):
/// each is a pointer now, so a number is refused and the game gets a zeroed buffer instead.
const READ_THROUGH: &[(&str, &str)] = &[
    ("_GET_PED_FLAG_FOR_ITEM_INTERACTION", "outData"),
    ("_GET_LAST_END_POINT_OF_ROUTE_IN_GPS_SLOT", "any2"),
    ("_GET_LAST_END_POINT_OF_ROUTE_IN_GPS_SLOT", "any3"),
    ("_GET_LIST_ENTRY_OF_FACTION", "outEntry"),
    ("_INVENTORY_TRY_GET_ITEMS_BY_PATHSET", "outItems"),
    ("_INVENTORY_TRY_GET_ITEMS_BY_PATHSET_DEEP", "outItems"),
    ("_FIND_SPAWN_POSITION_FOR_PED", "outResult"),
    ("_GET_CHARGE_REPORT_FOR_PED", "outReport"),
    ("_TRY_GET_DISPLAY_MEDIA_INFO", "outInfo"),
    ("_TRY_GET_LOCATION_ASSET", "outAsset"),
    ("NETWORK_HANDLE_FROM_STRING", "outHandle"),
    ("_GET_OBJECT_EFFECT_PARAM_FLOAT", "outValue"),
    ("_GET_OBJECT_EFFECT_PARAM_INT", "outValue"),
    ("_GET_SPORTS_PED_DATA", "outData"),
    ("_TAG_GET_TRANSFORM", "any2"),
    ("_TAG_GET_TRANSFORM", "any3"),
    ("_TAG_TRY_GET_TRANSFORM", "any2"),
    ("_TAG_TRY_GET_TRANSFORM", "any3"),
    ("_TASK_SETUP_ROBBERY_FIXTURE", "outFixture"),
    ("_SET_ENTITY_OWNER", "owner"),
    ("_CREATE_LOCALIZED_TEXT", "args"),
    ("_IS_POINT_IN_AREA_TYPE", "any0"),
    ("_CALCULATE_OBJECT_PATH", "any1"),
    ("_SET_SPORTS_PED_DATA", "data"),
    ("_ADD_BUDDY_AREA", "area"),
    ("_CREATE_PED_POPULATION_SET", "any6"),
    ("_CREATE_PED_VARIANT", "any6"),
    ("_CREATE_PED_WITH_FLAGS", "any6"),
    ("_SET_ATTENTION_TARGETS_FOR_PED", "targets"),
    ("_CREATE_SCRIPT_ARGUMENT_PACKET", "any0"),
    ("_CLEAR_GROUP_POI_INFO", "any1"),
    ("_CLEAR_GROUP_POI_STATE", "any1"),
    ("_TASK_VEHICLE_DOOR_INTERACT", "any1"),
    ("_TASK_VEHICLE_ENTRY_INTERACT", "any1"),
];

/// Natives no argument makes safe (batch 52): an object's address, another thread's script
/// code, a stack block sized by a count, an output array at an entity's handle.
const READ_THROUGH_REFUSED: &[&str] = &[
    "_EVENTS_UI_NOTIFY_FIELD_CHANGED",
    "_EVENTS_UI_NOTIFY_FIELD_CHANGED_BY_HASH",
    "_INVOKE_SCRIPT_THREAD_METHOD",
    "_SET_ENTITY_RENDER_TARGETS",
    "_SUBMIT_SCRIPT_EVENT_TO_THREAD",
    "_FIND_SCRIPT_HANDLER_THREADS",
];

/// A number that looks like an address in the game's image.
const ADDRESS: f64 = 140_694_538_682_368.0;

#[test]
fn a_cell_the_game_reads_through_takes_a_buffer_and_never_a_number() {
    for (name, parameter) in READ_THROUGH {
        let native = named(name);
        let at = native
            .parameters
            .iter()
            .position(|p| p.name == *parameter)
            .unwrap_or_else(|| panic!("{name}.{parameter}"));
        assert!(
            matches!(native.parameters[at].kind, Kind::Pointer(_)),
            "{name}.{parameter}"
        );
        // A number is refused on both ends; nil is the zeroed buffer.
        let mut numbered = plain_arguments(native);
        numbered[at] = json!(ADDRESS);
        assert!(prepare(native, &numbered).is_err(), "{name}.{parameter}");
        let mut scratch = Scratch::heap(native.scratch_bytes());
        assert!(
            marshal(native, &numbered, &mut scratch).is_err(),
            "{name}.{parameter}"
        );
        let empty = plain_arguments(native);
        if let Err(error) = prepare(native, &empty) {
            panic!("{name}.{parameter}: {error}");
        }
        if let Err(error) = marshal(native, &empty, &mut scratch) {
            panic!("{name}.{parameter}: {error:?}");
        }
    }
    for name in READ_THROUGH_REFUSED {
        assert!(named(name).refusal().is_some(), "{name}");
    }
}

/// Natives whose one buffer can only fault or be kept (batch 53, `docs/design/NATIVES-TRACED.md`).
/// The game keeps the buffer's address as a script handle: the callback adders.
const KEPT_BUFFER_REFUSED: &[&str] = &[
    "_ADD_CONVERSATION_CALLBACK",
    "_ADD_RADIO_EMITTER_STATE_CALLBACK",
    "_ADD_RADIO_EMITTER_TOGGLE_CALLBACK",
    "_ADD_RADIO_EMITTER_TUNE_CALLBACK",
    "_ADD_RADIO_STATION_CALLBACK",
    "_ADD_SCRIPTED_MUSIC_CALLBACK",
    "_ADD_SCRIPTED_MUSIC_EVENT_CALLBACK",
    "_REGISTER_ENTITY_EVENT_HANDLER",
    "_REGISTER_ENTITY_EVENT_HANDLER_DEFERRED",
    "_REGISTER_INTERACTION_CALLBACK",
    "_REGISTER_TRACKED_CALLBACK",
];

/// The game reads the type of the object at the buffer's first cell with no null test: a zeroed
/// buffer faults, and no resource value is an object.
const OBJECT_TYPE_REFUSED: &[&str] = &[
    "INVENTORY_COMPARE_GUIDS",
    "_INVENTORY_ADD_ITEM_BY_GUID",
    "_INVENTORY_COMMIT_BUY_AWARD",
    "_INVENTORY_COMMIT_ITEMS",
    "_INVENTORY_COMMIT_ITEM_CHANGE",
    "_INVENTORY_COMMIT_ITEM_REQUEST",
    "_INVENTORY_CONSUME_ITEM_REQUEST",
    "_INVENTORY_CREATE_ITEM_COLLECTION_BY_REQUEST",
    "_INVENTORY_MOVE_INVENTORY_ITEM",
    "_INVENTORY_SELL_ITEM",
    "_INVENTORY_SET_TRANSACTION_INFO",
    "_INVENTORY_SPEND_ITEM",
    "_INVENTORY_SWAP_INVENTORY_ITEM",
    "_INVENTORY_UNEQUIP_ITEM",
    "_INVENTORY_USE_STACKABLE_ITEM",
    "_REGISTER_OBJECT",
    "_GET_AREA_DATA_CUSTOM_STRUCT",
    "_GET_AREA_DATA_STRUCT_FROM_ARRAY",
    "_GET_FIXTURE_ROBBERY_INFO",
    "_SET_FIXTURE_ROBBERY_INFO",
    "_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_ON_ENTITY",
];

/// Batch 55: the game adds the buffer's address (or the slot holding it) to a script thread's
/// handle table, through any of the 14 functions that do (`lock cmpxchg [reg+0x1608]`), or
/// stores it in a global (`_SET_RUNNING_SCRIPT_CALLBACK`).
const HANDLE_KEPT_REFUSED: &[&str] = &[
    "SETTIMERA",
    "_ADD_LISTENER_TO_PED_BLACKBOARD_KEY",
    "_INVENTORY_LISTENER_CREATE",
    "_INVENTORY_SET_ITEM_CHANGED_CALLBACK",
    "_INVENTORY_SET_TRANSFER_CALLBACK",
    "_REGISTER_GAMEMODE_CALLBACK",
    "_REGISTER_GLOBAL_SAVE_DATA",
    "_REGISTER_GOAL_CONTEXT_CALLBACKS",
    "_REGISTER_INTERACTION_CANCELLED_CALLBACK",
    "_REGISTER_INTERACTION_COMPLETION_CALLBACK",
    "_REGISTER_INTERACTION_END_CALLBACK",
    "_REGISTER_INTERACTION_ON_TRIGGERED",
    "_REGISTER_INTERACTION_ON_USE_BEGIN",
    "_REGISTER_INTERACTION_ON_USE_CHANGED",
    "_REGISTER_INTERACTION_ON_USE_ENDED",
    "_REGISTER_LAW_RECORD_CALLBACK",
    "_REGISTER_LAW_RECORD_UPDATE_CALLBACK",
    "_REGISTER_ON_ANY_DOOR_EVENT",
    "_REGISTER_ON_DOOR_ENTITY_CHANGED",
    "_REGISTER_ON_DOOR_EVENT",
    "_REGISTER_ON_DOOR_FLAG_CHANGED",
    "_REGISTER_ON_DOOR_OPEN_RATIO_CHANGED",
    "_REGISTER_PERSCHAR_OUTFIT_CHANGED_CALLBACK",
    "_REGISTER_PERSCHAR_OUTFIT_ITEMS_CHANGED_CALLBACK",
    "_REGISTER_SAVE_DATA_STRUCT",
    "_REGISTER_SAVE_DATA_WRAPPED",
    "_REGISTER_SCRIPT_EVENT_HANDLER",
    "_REGISTER_SCRIPT_TIMER",
    "_SERIALIZE_SCRIPT_OBJECT",
    "_SET_ACTIVITY_CALLBACK",
    "_SET_INSTANCE_CALLBACK",
    "_SET_THIS_SCRIPT_STATE_CALLBACK",
    "_SYNC_TRY_REGISTER_SCREENSHOT_CALLBACK",
    "_TAG_ASSIGN_SCOPE_LOADED_CALLBACK",
    "_TAG_ASSIGN_SCOPE_SPAWNED_CALLBACK",
    "_TAG_UPDATE_SCOPE_ASYNC_WITH_CALLBACK",
    "_SET_RUNNING_SCRIPT_CALLBACK",
];

#[test]
fn a_native_that_keeps_its_buffer_or_reads_an_object_from_it_is_refused() {
    let table = crate::table();
    for name in KEPT_BUFFER_REFUSED
        .iter()
        .chain(OBJECT_TYPE_REFUSED)
        .chain(HANDLE_KEPT_REFUSED)
    {
        let native = named(name);
        assert!(native.denied, "{name}");
        assert!(native.refusal().is_some(), "{name}");
        assert!(native.framework_refusal().is_some(), "{name}");
        let domain = crate::domain_name(native.namespace);
        assert!(table.callable(&domain, name).is_err(), "{name}");
        assert!(prepare(native, &plain_arguments(native)).is_err(), "{name}");
    }
}
