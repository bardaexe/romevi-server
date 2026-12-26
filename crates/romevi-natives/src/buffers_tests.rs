// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pointer parameters with a layout: placement, structs a resource fills, class headers,
//! GUIDs, and what comes back. Stand-in handlers read the buffers the way the game's do.

use super::structs::to_hex;
use super::*;
use serde_json::{Value, json};

/// The layouts of the table (`tools/natives/layouts.tsv`), as the layout audit and the hand
/// reading found them (docs/design/NATIVES-TRACED.md, batch "native buffers"). A new row
/// fails this list, so that it is looked at.
const LAYOUTS: [(&str, &str, &str); 201] = [
    ("TASK_FOLLOW_NAV_MESH_TO_COORD", "args", "at8,in78,ptr70"),
    (
        "ATTACH_ENTITY_TO_ENTITY_PHYSICALLY",
        "args",
        "at8,in60,size60",
    ),
    (
        "_CONSTRAIN_ENTITY_TO_ENTITY",
        "constraint",
        "at8,in48,size40",
    ),
    ("_REPORT_PED_CRIME_WITH_ID", "crime", "at8,in50,ptr20"),
    ("REPORT_CRIME", "crime", "at8,ina0"),
    ("_MAKE_PED_REPORT_CRIME", "crime", "at8,ina0"),
    (
        "_CREATE_SCRIPT_AREA",
        "shape",
        "at8,in70,classD6B16E1E|2E7790AD|9227B471|E62146FC|CE2030E3|ED547FD8",
    ),
    (
        "_SET_SCRIPT_AREA_SHAPE",
        "shape",
        "at8,in70,classD6B16E1E|2E7790AD|9227B471|E62146FC|CE2030E3|ED547FD8",
    ),
    ("GIVE_PLAYER_RAGDOLL_CONTROL", "outData", "at8"),
    ("_GET_RANDOM_POINT_NEAR_COORDS", "outCoords", "at8"),
    ("_GET_WANTED_INCIDENT_INFO", "outInfo", "at8"),
    ("SET_AMMO_IN_CLIP", "weaponGuid", "in10"),
    ("_CAN_PED_EQUIP_WEAPON_GUID", "guid", "in10"),
    ("_RELOAD_PED_WEAPON_BY_GUID", "guid", "in10"),
    // Found by the audit beyond the plan's list: the same GUID reader (`+0x10FF7B0`).
    ("_REMOVE_WEAPON_FROM_PED_BY_GUID", "weaponGuid", "in10"),
    // Batch 36: GUIDs the same reader takes (`+0x10FF7B0`), typed `InventoryGuid*`.
    ("GET_PED_WEAPONTYPE_IN_SLOT", "guid", "in10"),
    ("INVENTORY_GET_CHILDREN_IN_SLOT_COUNT", "guid", "in10"),
    ("INVENTORY_GET_GUID_FROM_ITEMID", "guid", "in10"),
    ("INVENTORY_GET_INVENTORY_ITEM", "inData", "in10"),
    ("INVENTORY_IS_INVENTORY_ITEM_EQUIPPED", "guid", "in10"),
    ("SET_CURRENT_PED_WEAPON_BY_GUID", "weaponUid", "in10"),
    ("_CAN_ENABLE_PED_WEAPON_GUID", "guid", "in10"),
    ("_CAN_PED_DROP_WEAPON_GUID", "guid", "in10"),
    ("_CAN_WEAPON_GUID_ACCEPT_COMPONENT", "guid", "in10"),
    ("_DOES_WEAPON_ITEM_HAVE_ANY_CATEGORY", "guid", "in10"),
    ("_DOES_WEAPON_ITEM_INFO_HAVE_ANY_CATEGORY", "guid", "in10"),
    ("_GET_AMMO_IN_PED_WEAPON_FROM_GUID", "itemGuid", "in10"),
    ("_GET_CURRENT_AMMO_TYPE_FROM_GUID", "weaponGuid", "in10"),
    ("_GET_DEFAULT_AMMO_LIST_FOR_INVENTORY_ITEM", "guid", "in10"),
    ("_GET_DEFAULT_AMMO_SLOT_FLAGS_FOR_WEAPON", "guid", "in10"),
    ("_GET_MAX_AMMO_IN_CLIP_BY_GUID", "guid", "in10"),
    ("_GET_PED_HAS_SPACE_FOR_WEAPON_GUID", "guid", "in10"),
    ("_GET_WEAPONTYPE_OF_PED_WEAPON_GUID", "guid", "in10"),
    ("_GET_WEAPON_CATEGORY_FROM_GUID", "guid", "in10"),
    ("_HAS_WEAPON_OBJECT_FOR_GUID", "guid", "in10"),
    ("_INVENTORY_EQUIP_ITEM_WITH_GUID", "guid", "in10"),
    ("_INVENTORY_GET_INVENTORY_ITEM_CHILD", "parentGuid", "in10"),
    (
        "_INVENTORY_GET_INVENTORY_ITEM_COUNT_WITH_GUID",
        "guid",
        "in10",
    ),
    (
        "_INVENTORY_GET_INVENTORY_ITEM_EQUIPPED_IN_SLOT",
        "guid",
        "in10",
    ),
    ("_INVENTORY_GET_ITEM_IS_NEW", "guid", "in10"),
    ("_INVENTORY_IS_WEAPON_ITEM_EQUIPPED", "guid", "in10"),
    ("_INVENTORY_TRANSFER_ITEM", "guid", "in10"),
    ("_INVENTORY_TRANSFER_ITEM", "otherGuid", "in10"),
    ("_MAKE_PED_DROP_WEAPON_BY_GUID", "guid", "in10"),
    ("_REMOVE_INVENTORY_GUID_FOR_MOVE", "guid", "in10"),
    ("_REMOVE_INVENTORY_ITEMS_BY_GUID", "guid", "in10"),
    ("_REMOVE_INVENTORY_ITEM_BY_GUID", "guid", "in10"),
    ("_SET_ITEM_FOR_ENTITY", "guid", "in10"),
    (
        "_TASK_VEHICLE_TRANSFER_INVENTORY_ITEM",
        "secondItem",
        "in10",
    ),
    // Handles read from their address: an item, two vehicles, an AI group.
    ("_INVENTORY_GET_FULL_INVENTORY_ITEM_DATA", "guid", "in10"),
    ("_STATSTRACKER_LOG_VEHICLE", "vehicle", "in10"),
    ("_STATSTRACKER_LOG_VEHICLE_ITEMS", "vehicle", "in10"),
    ("_DO_AI_GROUP_CLEANUP", "inOutGroup", "in10"),
    ("_TASK_VEHICLE_TRANSFER_INVENTORY_ITEM", "inData", "in10"),
    ("_TOGGLE_PED_WEAPON_BY_GUID", "guid", "in10"),
    // Batch 36: structs a resource fills (structs.toml): the audit's clean read-only
    // candidates, PLAY_ENTITY_SCRIPTED_ANIM's by hand.
    ("PLAY_ENTITY_SCRIPTED_ANIM", "args", "in90"),
    ("FIRE_SINGLE_BULLET", "args", "in68"),
    ("_SET_CAM_DOF_PARAMS", "args", "in20"),
    ("TASK_MELEE", "settings", "in48"),
    ("TASK_GRAPPLE", "settings", "in48"),
    ("TASK_PUT_PED_DIRECTLY_INTO_MELEE", "args", "in48"),
    ("TASK_PUT_PED_DIRECTLY_INTO_GRAPPLE", "settings", "in48"),
    // Batch 37: more clean read-only structs (structs.toml).
    ("_ADD_DECAL_WITH_PARAMS", "params", "in80"),
    ("TASK_SHOOT_WITH_WEAPON", "args", "in68"),
    ("_CREATE_SHOCKING_EVENT", "args", "in98"),
    ("_INVERSE_KINEMATICS_REQUEST_LOOK_AT", "args", "in78"),
    ("_START_ITEM_INTERACTION", "args", "in60,ptr48"),
    // Batch 40: two more read structs (structs.toml).
    ("CAN_START_ITEM_INTERACTION", "args", "in48"),
    ("_ROPE_ADD_ATTACHMENT", "attachment", "ind8"),
    // Four more read structs of values only (structs.toml).
    ("_TASK_CHECK_ITEM_INTERACTION_STATE", "conditions", "in14"),
    ("_TASK_WANDER_WITH_SPEED", "speedSettings", "in14"),
    ("_UPDATE_PED_TASK_TRAVEL_SPEED", "speedSettings", "in14"),
    ("_TASK_LEAD_PED_WITH_SPEED", "speedSettings", "in14"),
    ("DELETE_ENTITY", "inOutEntity", "in10"),
    ("SET_ENTITY_AS_NO_LONGER_NEEDED", "inOutEntity", "in10"),
    ("DELETE_OBJECT", "inOutObject", "in10"),
    ("DELETE_PED", "inOutPed", "in10"),
    ("DELETE_VEHICLE", "inOutVehicle", "in10"),
    ("DELETE_MISSION_TRAIN", "train", "in10"),
    ("SET_MISSION_TRAIN_AS_NO_LONGER_NEEDED", "train", "in10"),
    ("_FLAG_VEHICLE_FOR_DELETION", "vehicle", "in10"),
    ("_DELETE_SCENARIO_POINT", "scenarioPoint", "in10"),
    ("_REMOVE_PARTICLE_FX_FROM_OBJECT", "inOutObject", "in10"),
    ("_ROPE_DELETE", "inOutRope", "in10"),
    ("REMOVE_BLIP", "inOutBlip", "in4"),
    ("_REMOVE_BLIP_AND_LINKED_HANDLE", "blip", "in4"),
    ("_REMOVE_BLIP_AND_LINKED_HANDLE", "linkedHandle", "in4"),
    ("REMOVE_VEG_MODIFIER_SPHERE", "vegModifierHandle", "in4"),
    ("CLEAR_SEQUENCE_TASK", "taskSequenceId", "in4"),
    (
        "REMOVE_NAVMESH_BLOCKING_OBJECT",
        "inOutBlockingObject",
        "in4",
    ),
    ("_GET_POINT_OF_ROUTE_IN_GPS_SLOT", "pointIndex", "in4"),
    ("_CLEAR_GROUP_POI_STATE", "state", "in4"),
    ("_ADD_TO_SECONDS_SINCE_BASE_YEAR", "timestamp", "in4"),
    ("_SUBTRACT_FROM_SECONDS_SINCE_BASE_YEAR", "timestamp", "in4"),
    (
        "_SUBTRACT_SECONDS_FROM_SECONDS_SINCE_BASE_YEAR",
        "inOutTimestamp",
        "in4",
    ),
    ("_SET_DAY_OF_MONTH_IN_SECONDS", "inOutSeconds", "in4"),
    ("_SET_HOURS_IN_SECONDS", "inOutSeconds", "in4"),
    (
        "_SET_MINUTES_OF_SECONDS_SINCE_BASE_YEAR",
        "inOutTimestamp",
        "in4",
    ),
    (
        "_SET_MONTH_OF_SECONDS_SINCE_BASE_YEAR",
        "inOutTimestamp",
        "in4",
    ),
    (
        "_SET_SECONDS_OF_SECONDS_SINCE_BASE_YEAR",
        "inOutTimestamp",
        "in4",
    ),
    (
        "_SET_YEAR_OF_SECONDS_SINCE_BASE_YEAR",
        "inOutTimestamp",
        "in4",
    ),
    ("_LOAD_GUID_ASSET", "guid", "in10"),
    ("_LOAD_GUID_ASSET_WITH_KEY", "guid", "in10"),
    ("_REMOVE_LOADED_GUID_ASSET", "guid", "in10"),
    ("_REMOVE_LOADED_GUID_ASSET_WITH_KEY", "guid", "in10"),
    ("_WEAPON_GET_OBJECT_FROM_INVENTORY_ITEM", "guid", "in10"),
    ("_GET_AMMO_IN_CLIP_BY_INVENTORY_UID", "inventoryUid", "in10"),
    ("_CLEAR_GROUP_POI_INFO", "info", "in10"),
    ("_ROPE_RELEASE_ATTACHMENT_BY_KEY", "key", "in10"),
    ("_ROPE_BREAK", "position", "in18"),
    ("_ROPE_SET_LENGTH", "length", "in24"),
    (
        "_POPULATION_PLACE_PERSCHAR_AT_COORDS_FACING",
        "args",
        "in20",
    ),
    ("_START_PLAYER_HANDOFF_SWITCH", "args", "in28"),
    ("_START_SHORT_SWITCH", "args", "in24"),
    ("_START_PLAYER_SWITCH_LONG", "args", "in40"),
    ("_TASK_ENTER_NEAREST_VEHICLE", "pedAndVehicle", "in20"),
    ("_FIND_CLOSEST_POINT_ON_ROAD", "args", "in58"),
    ("_FIND_CLOSEST_VEHICLE_NODE", "args", "in50,ptr40"),
    (
        "GET_NTH_CLOSEST_VEHICLE_NODE_FAVOUR_DIRECTION",
        "nodeFilter",
        "in50,ptr40",
    ),
    ("TASK_CONFRONT", "args", "in28,ptr18"),
    ("_SET_SPORTS_PED_DATA", "data", "at8,in68"),
    ("_GET_SPORTS_PED_DATA", "outData", "at8"),
    ("REQUEST_VOLUME_LOCK_WITH_ARGS", "args", "in50,ptr28,ptr40"),
    ("_SET_SCRIPT_ENTITY_INTERACTION_TARGET", "target", "in40"),
    ("_TASK_INVESTIGATION_ADVANCED", "args", "in50"),
    ("_TASK_DROP_ENTITY", "args", "in80,ptr28,ptr30,ptr38"),
    ("_DOES_VOLUME_WITH_ARGS_EXIST", "args", "in48,ptr28,ptr40"),
    ("_GET_ALL_MATCHING_VOLUMES", "args", "in48,ptr28,ptr40"),
    ("_TRY_ACQUIRE_VOLUME_LOCK", "args", "in48,ptr28,ptr40"),
    ("_TASK_ENTITY_INTERACTION", "args", "in60"),
    ("_TASK_HANDOVER", "args", "in60"),
    ("_TASK_VEHICLE_DOOR_INTERACT", "args", "in60"),
    ("_TASK_VEHICLE_ENTRY_INTERACT", "args", "in60"),
    ("_TASK_VEHICLE_STORAGE_INTERACTION", "args", "in60"),
    ("_TASK_VEHICLE_TRANSFER_INVENTORY_ITEM", "args", "in60"),
    ("TASK_ENTER_TRANSPORT", "args", "in98,ptr0,ptr8,ptr10"),
    ("TASK_EXIT_TRANSPORT", "args", "inb0,ptr0,ptr8,ptr10"),
    ("TASK_ENTER_ANIM_SCENE", "animScene", "in40"),
    ("_INVERSE_KINEMATICS_POINT_AT", "args", "in4c"),
    ("_DELETE_FOCUS_FRUSTUM", "frustum", "in8"),
    ("_DELETE_FOCUS_FRUSTUM_AFTER_TIME", "frustum", "in8"),
    // Handles, ids, places and structs the entity, object and miscellaneous natives read.
    ("SET_PED_AS_NO_LONGER_NEEDED", "ped", "in10"),
    ("SET_VEHICLE_AS_NO_LONGER_NEEDED", "vehicle", "in10"),
    ("SET_OBJECT_AS_NO_LONGER_NEEDED", "object", "in10"),
    ("_DELETE_CARRIABLE", "entity", "in10"),
    ("_RELEASE_CARRIABLE_ENTITY", "entity", "in10"),
    ("_GET_MODEL_EXTENSION_HASH", "entity", "in10"),
    ("_GET_OBJECT_ITEM_TYPE_HASH", "entity", "in10"),
    ("_SET_MODEL_EXTENSION_HASH", "entity", "in10"),
    ("_STOP_SCRIPT_TIMER", "timer", "in4"),
    (
        "_GET_LAST_END_POINT_OF_ROUTE_IN_GPS_SLOT",
        "distance",
        "in4",
    ),
    ("_ADJUST_COORD_TO_GROUND", "coords", "in10"),
    ("_IS_POINT_IN_AREA_TYPE", "coords", "in10"),
    ("_SET_CACHED_ESTATE_GUID", "guid", "in10"),
    ("_SYNC_GET_REGISTERED_ENTITY_FROM_GUID", "guid", "in10"),
    ("_SYNC_GET_REGISTERED_ENTITY_BY_KEY", "key", "in8"),
    ("_GET_PROPERTY_LABEL_HASH", "property", "in4"),
    ("_CONDITION_ACTIVATE", "condition", "in18"),
    ("_SET_ENTITY_OWNER", "owner", "in34"),
    ("_CALCULATE_OBJECT_PATH", "pathParams", "at8,in68"),
    ("_INSERT_INCIDENT_LOCATION", "data", "in10"),
    ("_TRY_ADD_LOCATION_STATUS", "statusData", "in4"),
    // Statistics, gamer handles, triggers and the blocks the interface and player natives read.
    ("_START_PLAYER_SWITCH_SCENE", "params", "in28"),
    ("_SHOW_DIALOG_WITH_OPTIONS", "options", "in28"),
    ("_SET_CAMERA_FILTER_TINT", "tint", "in28"),
    ("_SET_OUTCOME_COOLDOWN_FOR_INSTANCE", "params", "in28"),
    ("_TRIGGER_PLAYER_STORED_VEHICLE_REQUEST", "params", "in8"),
    ("_UNLINK_INTERACTIVE_FOCUS", "focus", "in4"),
    ("_SET_PLAYER_SPECIAL_ABILITY_PARAMS", "params", "in10,ptr0"),
    ("_SET_ROBBERY_CONFIG_OVERRIDES", "overrides", "in10,ptr0"),
    ("_SET_PLAYER_LEAD_AND_CONVERSE_TARGET", "params", "in8"),
    ("_SET_PLAYER_WORLD_TRIGGER_TARGET", "target", "in30"),
    ("NETWORK_SET_LOCAL_PLAYER_INVINCIBLE_TIME", "times", "in18"),
    ("_REGISTER_ENTITY_FOCUS_TARGET", "params", "in20"),
    ("_REGISTER_GENERIC_INTERACTIVE_FOCUS", "params", "in30"),
    ("_REGISTER_WORLD_TRIGGER_FROM_STRUCT", "params", "in38"),
    ("STAT_ID_GET_BOOL", "statId", "in10"),
    ("STAT_ID_GET_DATE", "statId", "in10"),
    ("STAT_ID_GET_FLOAT", "statId", "in10"),
    ("STAT_ID_GET_INT", "statId", "in10"),
    ("STAT_ID_IS_VALID", "statId", "in10"),
    ("STAT_ID_SET_BOOL", "statId", "in10"),
    ("STAT_ID_SET_FLOAT", "statId", "in10"),
    ("STAT_ID_SET_INT", "statId", "in10"),
    ("_STAT_ID_GET_UINT64", "statId", "in10"),
    ("_STAT_ID_INCREMENT_FLOAT", "statId", "in10"),
    ("_STAT_ID_INCREMENT_INT", "statId", "in10"),
    ("_STAT_ID_SET_GREATER_INT", "statId", "in10"),
    ("NETWORK_ARE_HANDLES_THE_SAME", "gamerHandle1", "in10"),
    ("NETWORK_ARE_HANDLES_THE_SAME", "gamerHandle2", "in10"),
    (
        "NETWORK_GET_PLAYER_FROM_GAMER_HANDLE",
        "gamerHandle",
        "in10",
    ),
    ("NETWORK_HASH_FROM_GAMER_HANDLE", "gamerHandle", "in10"),
    ("NETWORK_IS_HANDLE_VALID", "gamerHandle", "in10"),
    ("_NETWORK_CAN_USE_ONLINE_PRIVILEGE", "gamerHandle", "in10"),
    (
        "_NETWORK_CHECK_PRIVILEGE_FOR_GAMER_HANDLE",
        "gamerHandle",
        "in10",
    ),
    (
        "_NETWORK_GET_DISPLAY_NAME_FROM_HANDLE",
        "gamerHandle",
        "in10",
    ),
    (
        "_NETWORK_GET_PROFILE_DATA_FROM_HANDLE",
        "gamerHandle",
        "in10",
    ),
    (
        "_CREATE_COMBAT_GROUP",
        "definition",
        "in80,ptr50,ptr58,ptr68",
    ),
    ("_ADD_BUDDY_AREA", "area", "in30"),
    ("_REQUEST_RAGDOLL_FOR_PED", "args", "in80"),
    ("_START_PLAYER_MULTI_SWITCH", "args", "in3c"),
];

const SPHERE: u32 = 0xD6B1_6E1E;
const GUID: &str = "000000000000000A000000000000000B";

fn named(name: &str) -> &'static Native {
    table().find(name).unwrap_or_else(|| panic!("{name}"))
}

/// The wire for `native`, every argument plain but parameter `at`, which is `value`.
fn wire_with(native: &Native, at: usize, value: Value) -> Vec<Value> {
    native
        .parameters
        .iter()
        .enumerate()
        .map(|(index, parameter)| match parameter.kind {
            _ if index == at => value.clone(),
            Kind::Guid | Kind::Pointer(_) => Value::Null,
            Kind::Vector => json!({"x": 0, "y": 0, "z": 0}),
            Kind::Bool => json!(false),
            Kind::Text | Kind::ScriptString => json!(""),
            _ => json!(1),
        })
        .collect()
}

fn index_of(native: &Native, parameter: &str) -> usize {
    native
        .parameters
        .iter()
        .position(|p| p.name == parameter)
        .unwrap()
}

/// The address the call gave parameter `at` (its one cell).
fn address(native: &Native, call: &Call, at: usize) -> u64 {
    let cell: usize = native.parameters[..at].iter().map(|p| p.kind.cells()).sum();
    call.cells()[cell]
}

/// Both ends refuse `value` for `parameter` of `name`, naming the native and the parameter.
fn refused_on_both_ends(name: &str, parameter: &str, value: Value, why: &str) {
    let native = named(name);
    let at = index_of(native, parameter);
    let given = wire_with(native, at, value);
    let error = prepare(native, &given).unwrap_err();
    assert!(
        error.contains(name) && error.contains(parameter) && error.contains(why),
        "{name}: {error}"
    );
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let error = marshal(native, &given, &mut scratch)
        .err()
        .unwrap()
        .to_string();
    assert!(
        error.contains(name) && error.contains(parameter) && error.contains(why),
        "{name} in the game: {error}"
    );
}

#[test]
fn the_table_s_layouts_are_exactly_the_audited_ones() {
    let mut found = Vec::new();
    for native in table().all() {
        for parameter in &native.parameters {
            if let Some(layout) = &parameter.layout {
                found.push((native.name, parameter.name));
                assert!(layout.fill <= OUT_BYTES, "{}", native.name);
                assert!(
                    native.refusal().is_none(),
                    "{}: a refused native has no layout",
                    native.name
                );
            }
        }
    }
    assert_eq!(found.len(), LAYOUTS.len(), "{found:?}");
    for (name, parameter, tokens) in LAYOUTS {
        let native = named(name);
        let layout = native.parameters[index_of(native, parameter)]
            .layout
            .as_ref()
            .unwrap_or_else(|| panic!("{name}.{parameter}"));
        assert_eq!(*layout, super::layout::parse(tokens).unwrap(), "{name}");
    }
}

#[test]
fn every_buffer_is_placed_as_its_layout_says() {
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    for native in table().all().iter().filter(|n| n.refusal().is_none()) {
        for (at, parameter) in native.parameters.iter().enumerate() {
            if !matches!(parameter.kind, Kind::Pointer(_)) {
                continue;
            }
            let value = match parameter.layout.as_ref().and_then(|l| l.class.as_ref()) {
                Some(Class::Hashes(hashes)) => json!({"struct": {"size": 8, "class": hashes[0]}}),
                _ => Value::Null,
            };
            let wire = prepare(native, &wire_with(native, at, value)).unwrap();
            let call = marshal(native, &wire, &mut scratch).unwrap();
            let residue = parameter.layout.as_ref().map_or(0, |l| l.at);
            assert_eq!(
                address(native, &call, at) % 16,
                residue as u64,
                "{} {}",
                native.name,
                parameter.name
            );
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[test]
fn the_nav_mesh_struct_s_vectors_are_aligned_for_the_game_s_loads() {
    use std::arch::x86_64::{_mm_load_ps, _mm_storeu_ps};
    let native = named("TASK_FOLLOW_NAV_MESH_TO_COORD");
    let at = index_of(native, "args");
    let nav = json!({"struct": {"size": 0x78, "set": [
        [0x08, "vector3", {"x": 1.0, "y": 2.0, "z": 3.0}],
        [0x18, "float", 2.0],
        [0x20, "int", -1],
        [0x48, "vector3", {"x": 4.0, "y": 5.0, "z": 6.0}],
    ]}});
    let wire = prepare_exact(native, &wire_with(native, at, nav)).unwrap();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(native, &wire, &mut scratch).unwrap();
    let args = address(native, &call, at);
    // The worker `+0x56DCF50` reads both vectors with `vmovaps`: 16-byte aligned or it faults.
    for (offset, expected) in [(0x08, [1.0, 2.0, 3.0]), (0x48, [4.0, 5.0, 6.0])] {
        let field = (args + offset) as *const f32;
        assert_eq!(field as usize % 16, 0, "{offset:#x}");
        let mut read = [0f32; 4];
        // SAFETY: an aligned 16-byte field of the call's buffer, checked just above.
        unsafe { _mm_storeu_ps(read.as_mut_ptr(), _mm_load_ps(field)) };
        assert_eq!(read[..3], expected);
    }
    // SAFETY: 4-byte fields of the call's buffer.
    unsafe {
        assert_eq!(((args + 0x18) as *const f32).read(), 2.0);
        assert_eq!(((args + 0x20) as *const i32).read(), -1);
    }
}

#[test]
fn a_class_the_native_checks_is_made_by_the_call() {
    // `cmp word [class+0x70], 0x60`, the class read through offset 0 with no null test.
    let attach = named("ATTACH_ENTITY_TO_ENTITY_PHYSICALLY");
    let at = index_of(attach, "args");
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    for value in [
        Value::Null,
        json!({"out": 4}),
        json!({"struct": {"size": 0x60}}),
    ] {
        let wire = prepare(attach, &wire_with(attach, at, value)).unwrap();
        let call = marshal(attach, &wire, &mut scratch).unwrap();
        let object = address(attach, &call, at);
        // SAFETY: the buffer's header, and the class block it points at, are the call's.
        let size = unsafe {
            let class = (object as *const u64).read();
            assert_ne!(class, 0, "the header is a class block");
            ((class as usize + CLASS_SIZE_AT) as *const u16).read()
        };
        assert_eq!(size, 0x60);
    }
    // The script areas switch on the class's name hash.
    let area = named("_CREATE_SCRIPT_AREA");
    let at = index_of(area, "shape");
    let sphere = json!({"struct": {"size": 0x20, "class": SPHERE, "set": [
        [0x08, "vector3", {"x": 1.0, "y": 2.0, "z": 3.0}], [0x18, "float", 5.0]]}});
    let wire = prepare(area, &wire_with(area, at, sphere)).unwrap();
    let call = marshal(area, &wire, &mut scratch).unwrap();
    let object = address(area, &call, at);
    // SAFETY: as above.
    let hash = unsafe {
        let class = (object as *const u64).read();
        ((class as usize + CLASS_HASH_AT) as *const u32).read()
    };
    assert_eq!(hash, SPHERE);
    // A class named by its name is hashed on the server.
    let named = json!({"struct": {"size": 8, "class": "sphere"}});
    let wire = prepare(area, &wire_with(area, at, named));
    assert!(
        wire.unwrap_err().contains("the class is one of"),
        "not one of the hashes it takes"
    );
}

#[test]
fn a_struct_is_checked_against_its_layout_on_both_ends() {
    let nav = "TASK_FOLLOW_NAV_MESH_TO_COORD";
    let set = |fields: Value| json!({"struct": {"size": 0x78, "set": fields}});
    refused_on_both_ends(
        nav,
        "args",
        set(json!([[0x76, "int", 1]])),
        "past the struct",
    );
    refused_on_both_ends(
        nav,
        "args",
        json!({"struct": {"size": 0x100, "set": [[0x80, "int", 1]]}}),
        "first 0x78 bytes",
    );
    refused_on_both_ends(nav, "args", json!({"struct": {"size": 0}}), "1 to 512");
    refused_on_both_ends(nav, "args", json!({"struct": {"size": 513}}), "1 to 512");
    // The pointer field at 0x70: by a 64-bit number, by two ints, by bytes.
    refused_on_both_ends(
        nav,
        "args",
        set(json!([[0x70, "int64", 1]])),
        "pointer field",
    );
    refused_on_both_ends(
        nav,
        "args",
        set(json!([[0x70, "int", 0], [0x74, "int", 1]])),
        "pointer field",
    );
    let mut bytes = vec![0u8; 0x78];
    bytes[0x71] = 1;
    refused_on_both_ends(
        nav,
        "args",
        json!({"struct": {"size": 0x78, "bytes": to_hex(&bytes)}}),
        "pointer field",
    );
    // Zero there is fine.
    let native = named(nav);
    let at = index_of(native, "args");
    assert!(
        prepare(
            native,
            &wire_with(native, at, set(json!([[0x70, "int64", 0]])))
        )
        .is_ok()
    );
    // A struct the game only writes takes nothing.
    refused_on_both_ends(
        "_GET_RANDOM_POINT_NEAR_COORDS",
        "outCoords",
        json!({"struct": {"size": 0x1C, "set": [[0x08, "float", 1.0]]}}),
        "only writes",
    );
    // Classes.
    let area = "_CREATE_SCRIPT_AREA";
    refused_on_both_ends(
        area,
        "shape",
        json!({"struct": {"size": 8, "class": 0x149E_6988u32}}),
        "one of",
    );
    refused_on_both_ends(
        area,
        "shape",
        json!({"struct": {"size": 8}}),
        "needs a class",
    );
    refused_on_both_ends(area, "shape", Value::Null, "class");
    refused_on_both_ends(
        "ATTACH_ENTITY_TO_ENTITY_PHYSICALLY",
        "args",
        json!({"struct": {"size": 0x60, "class": SPHERE}}),
        "takes no class",
    );
    // The header is the call's: a resource cannot put an address there.
    refused_on_both_ends(
        "ATTACH_ENTITY_TO_ENTITY_PHYSICALLY",
        "args",
        json!({"struct": {"size": 0x60, "set": [[0, "int64", 0x7FF6_0000_0000u64]]}}),
        "class header",
    );
    // A GUID only where the game reads one; a string never where a buffer is placed.
    refused_on_both_ends(
        "_GET_RANDOM_POINT_NEAR_COORDS",
        "outCoords",
        json!({"guid": GUID}),
        "no GUID",
    );
    refused_on_both_ends(nav, "args", json!("text"), "never a string");
}

#[test]
fn what_comes_back_holds_no_address_and_goes_round_again() {
    let native = named("TASK_FOLLOW_NAV_MESH_TO_COORD");
    let at = index_of(native, "args");
    let first =
        json!({"struct": {"size": 0x78, "set": [[0x18, "float", 2.0], [0x5C, "entity", GUID]]}});
    let wire = prepare(native, &wire_with(native, at, first)).unwrap();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(native, &wire, &mut scratch).unwrap();
    let args = address(native, &call, at);
    // The game writes an address into the pointer field (as a native that allocates would).
    // SAFETY: the pointer field of the call's buffer.
    unsafe { ((args + 0x70) as *mut u64).write(args) };
    let results = call.results();
    drop(call);
    let Some(Value::String(hex)) = results.last().and_then(|r| r.get("struct")) else {
        panic!("{results:?}");
    };
    let bytes = structs::from_hex(hex).unwrap();
    assert_eq!(bytes.len(), 0x78);
    assert!(
        bytes[0x70..0x78].iter().all(|b| *b == 0),
        "the pointer field is wiped"
    );
    assert_eq!(
        struct_get(Some(hex), 0x78, 0x18, "float").unwrap(),
        json!(2.0)
    );
    assert_eq!(
        struct_get(Some(hex), 0x78, 0x5C, "entity").unwrap(),
        json!(GUID)
    );
    // Given back as it came: the second call has the same bytes.
    let again = json!({"struct": {"size": 0x78, "bytes": hex}});
    let wire = prepare(native, &wire_with(native, at, again)).unwrap();
    let call = marshal(native, &wire, &mut scratch).unwrap();
    let args = address(native, &call, at);
    // SAFETY: 0x78 bytes of the call's buffer.
    let laid = unsafe { std::slice::from_raw_parts(args as *const u8, 0x78) };
    assert_eq!(laid, &bytes[..]);
    // A class header goes back as zeros.
    drop(call);
    let attach = named("ATTACH_ENTITY_TO_ENTITY_PHYSICALLY");
    let at = index_of(attach, "args");
    let wire = prepare(
        attach,
        &wire_with(attach, at, json!({"struct": {"size": 0x60}})),
    )
    .unwrap();
    let call = marshal(attach, &wire, &mut scratch).unwrap();
    let results = call.results();
    let hex = results[0]["struct"].as_str().unwrap();
    assert!(structs::from_hex(hex).unwrap()[..8].iter().all(|b| *b == 0));
}

#[test]
fn a_guid_goes_in_as_sixteen_bytes_and_out_as_a_handle() {
    let ammo = named("SET_AMMO_IN_CLIP");
    let at = index_of(ammo, "weaponGuid");
    // A handle as both runtimes send it.
    let wire = prepare_exact(ammo, &[Value::Null, json!({"handle": GUID}), json!(12)]).unwrap();
    assert_eq!(wire[at], json!({"guid": GUID}));
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(ammo, &wire, &mut scratch).unwrap();
    let guid = address(ammo, &call, at);
    // SAFETY: 16 bytes of the call's buffer; read as the game's GUID reader (`+0x10FF7B0`) does.
    let read = unsafe { std::slice::from_raw_parts(guid as *const u8, 16) };
    assert_eq!(read[..8], 0xBu64.to_le_bytes());
    assert_eq!(read[8..], 0xAu64.to_le_bytes());
    assert_eq!(
        call.results(),
        [json!(false)],
        "its result only: a GUID gives nothing back"
    );
    drop(call);
    // An API object stays for the game to resolve; untouched, it never reaches the native.
    let wire = prepare_exact(ammo, &[Value::Null, json!({"player": 4}), json!(12)]).unwrap();
    assert_eq!(wire[at], json!({"guid": {"player": 4}}));
    assert!(marshal(ammo, &wire, &mut scratch).is_err());
    // A handle where no GUID is read, and a GUID for another parameter, are mistakes.
    assert!(
        prepare_exact(
            ammo,
            &[
                Value::Null,
                json!({"handle": GUID}),
                json!({"handle": GUID})
            ]
        )
        .is_err()
    );
    // Out('guid') is Out('entity').
    let source = named("_GET_PED_EQUIPPED_WEAPON_GUID");
    let mut cells = Vec::new();
    for kind in ["guid", "entity"] {
        let wire = prepare_exact(source, &[Value::Null, json!({"out": kind})]).unwrap();
        let call = marshal(source, &wire, &mut scratch).unwrap();
        let out = address(source, &call, 1);
        // SAFETY: the call's buffer: the game writes the GUID there.
        unsafe { (out as *mut u128).write_unaligned(0xA_u128 << 64 | 0xB) };
        cells.push(call.results());
    }
    assert_eq!(cells[0], cells[1]);
    assert_eq!(cells[0], [json!(GUID)]);
    // An entity parameter takes a handle as its hex.
    let health = named("SET_ENTITY_HEALTH");
    let wire = prepare(health, &[json!({"handle": GUID}), json!(100)]).unwrap();
    assert_eq!(wire[0], json!(GUID));
}

#[test]
fn hashes_and_handles_in_a_struct_are_put_in_the_wire_s_form() {
    let native = named("_REPORT_PED_CRIME_WITH_ID");
    let at = index_of(native, "crime");
    let value = json!({"struct": {"size": 0x50, "set": [
        [0x08, "hash", "crime"],
        [0x0C, "entity", {"handle": GUID}],
        [0x30, "entity", {"player": 3}],
    ]}});
    let wire = prepare(native, &wire_with(native, at, value)).unwrap();
    let set = &wire[at]["struct"]["set"];
    assert_eq!(set[0][2], json!(joaat("crime")));
    assert_eq!(set[1][2], json!(GUID));
    assert_eq!(set[2][2], json!({"player": 3}));
    // In the game, after resolution, the entity is its bytes.
    let mut resolved = wire.clone();
    romevi_session::native_args::resolve_handles(&mut resolved, |_| None, |_| Some(0xC)).unwrap();
    assert_eq!(
        resolved[at]["struct"]["set"][2][2],
        json!(format!("{:032X}", 0xC))
    );
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(native, &resolved, &mut scratch).unwrap();
    let object = address(native, &call, at);
    // SAFETY: 16 bytes of the call's buffer.
    assert_eq!(
        unsafe { ((object + 0x30) as *const u64).read_unaligned() },
        0xC
    );
}

#[test]
fn the_layout_column_names_pointer_parameters_the_native_takes() {
    let line = |layout: &str| {
        format!(
            "94CF96E6CE45C1FD\t4BF4810\tMISC\tSOME_NATIVE\ttraced\tvoid\tcount:int,data:Any*\t\t\t{layout}\n"
        )
    };
    let parse = |layout: &str| super::table::Table::parse(Box::leak(line(layout).into_boxed_str()));
    let table = parse("data=at8,in20").unwrap();
    let layout = table.all()[0].parameters[1].layout.clone().unwrap();
    assert_eq!((layout.at, layout.fill), (8, 0x20));
    for (bad, why) in [
        ("other=at8", "does not take"),
        ("count=at8", "not a pointer"),
        ("data=at8;data=in8", "twice"),
        ("data=at4", "0 or 8"),
        ("data", "parameter=tokens"),
    ] {
        let error = parse(bad).err().unwrap_or_else(|| panic!("{bad}"));
        assert!(error.contains(why), "{bad}: {error}");
    }
}

#[test]
fn a_struct_without_a_layout_is_room_the_game_writes() {
    // `_STRING_TO_TEXT_LABEL` writes its text into `outText`: an empty struct gives the room and
    // brings the text back.
    let label = named("_STRING_TO_TEXT_LABEL");
    let wire = prepare(
        label,
        &[json!("hi"), json!({"struct": {"size": 16}}), json!(16)],
    )
    .unwrap();
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let call = marshal(label, &wire, &mut scratch).unwrap();
    let out = address(label, &call, 1);
    // SAFETY: 3 bytes of the call's 16-byte buffer.
    unsafe { std::ptr::copy_nonoverlapping(c"hi".as_ptr().cast::<u8>(), out as *mut u8, 3) };
    let results = call.results();
    let hex = results[0]["struct"].as_str().unwrap();
    assert_eq!(struct_get(Some(hex), 16, 0, "string").unwrap(), json!("hi"));
    // Nothing may be filled where the table names no layout.
    let filled = json!({"struct": {"size": 16, "set": [[0, "int", 1]]}});
    assert!(prepare(label, &[json!("hi"), filled, json!(16)]).is_err());
}

#[test]
fn a_struct_the_game_stores_aligned_is_not_placed_as_a_script_object() {
    // `_GET_CURRENT_MISSION_AREA_INFO` writes `outData` with aligned 16-byte stores at 0 and
    // 0x10 (natives batch 32): no layout, so the call's plain buffer, 16-aligned and 512 bytes.
    let area = named("_GET_CURRENT_MISSION_AREA_INFO");
    let at = index_of(area, "outData");
    assert!(area.parameters[at].layout.is_none());
    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    for value in [json!({"out": 7}), json!({"struct": {"size": 0x38}})] {
        let wire = prepare(area, &wire_with(area, at, value)).unwrap();
        let call = marshal(area, &wire, &mut scratch).unwrap();
        assert_eq!(address(area, &call, at) % 16, 0);
    }
    const { assert!(OUT_BYTES >= 0x38) };
}
