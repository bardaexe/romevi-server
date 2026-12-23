// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Natives that are not available to resources: every way a resource could call one refuses it, on
//! the server and again in the game.

use crate::index_limit_tests::named;
use crate::{Scratch, marshal, prepare};
use serde_json::{Value, json};

/// Each round in table order of its namespaces.
const NOT_AVAILABLE: &[&str] = &[
    "_CREATE_BLACKBOARD_BOOL_LISTENER",
    "_CREATE_BLACKBOARD_FLOAT_LISTENER",
    "_CREATE_BLACKBOARD_QUATERNION_LISTENER",
    "_CREATE_BLACKBOARD_VECTOR2_LISTENER",
    "_CREATE_BLACKBOARD_VECTOR_LISTENER",
    "_CREATE_PROPERTY_LISTENER",
    "_REGISTER_SCRIPTED_AUDIO_CALLBACK",
    "_REGISTER_SCRIPTED_AUDIO_SCENE_CALLBACK",
    "REQUEST_META_PED_COMPONENT",
    "_REGISTER_SCRIPT_POST_CALLBACK",
    "_REGISTER_SCRIPT_PRE_CALLBACK",
    "_REGISTER_SCRIPT_ENTITY_EVENT_HANDLER",
    "_REGISTER_DIALOG_CALLBACK",
    "_REGISTER_UI_MESSAGE_CALLBACK",
    "_INVENTORY_CHANGE_LISTENER_CREATE",
    "_ITEMDATABASE_GET_BUNDLE_INFO",
    "_BUILD_DATA_FIELD_ARRAY",
    "_GET_NEXT_NEWS_ITEM_TO_DELIVER",
    "_GET_NEXT_SOCIAL_MEDIA_POST_TO_DELIVER",
    "_GET_OPEN_ACTIVITIES_OF_TYPE",
    "_TRY_APPLY_LOCATION_GROUP",
    "_UNAPPLY_LOCATION_GROUP",
    "_SET_PERSISTENT_HASH_LIST_ACTIVE",
    "_SET_PERSISTENT_HASH_LIST_INACTIVE",
    "VI_CREATE_PED_ASYNC",
    "_CHANGE_PED_DEFERRED_VALUE",
    "_CREATE_PED_OUTFIT",
    "_REGISTER_PED_EVENT_CALLBACK",
    "_DEQUEUE_EVENTS_IN_GROUP",
    "_GET_ENTITY_FIXTURE_TRANSFORM",
    "_GET_LOADED_ROBBERY_SITE_INFO",
    "_POST_SCRIPT_SIGNAL",
    "_READ_SCRIPT_COMPONENT_OF_TYPE",
    "_REGISTER_GLOBAL_CALLBACK",
    "_REGISTER_HASH_CALLBACK",
    "_REGISTER_SAVE_DATA_CALLBACK",
    "_SET_ROBBERY_FLAGS",
    "_TRY_GET_SCRIPT_COMPONENT_OF_TYPE",
    "_START_NEW_SCRIPT_WITH_DELEGATE",
    "_CREATE_ANIM_MOTION_NODE",
    "_CREATE_ANIM_MOTION_NODE_EXTENDED",
    "_REGISTER_PAGE_CALLBACK",
    "_SET_UIAPP_EVENT_HANDLER",
    "_SET_VEHICLE_ACTION_CALLBACKS",
    "_GET_TYPE_HANDLE",
    "DECOR_SET_PLAYER_INDEX",
    "_INIT_SCRIPTED_GPS_ROUTE_PARAMS",
    "_INIT_SCRIPTED_GPS_ROUTE_SETTINGS",
    "_SET_SCRIPT_OBJECT_SERIALIZED_DATA",
    "_RECORD_MESSAGE_HISTORY_ENTRY",
    "_ADD_SHAPE_TO_SCRIPT_AREA",
    "_FIND_SPAWN_POSITION_FOR_PED",
    "_GET_BALL_ALONG_POOL_CUE_DIRECTION",
    "_GET_BALL_FIRST_CONTACT_EVENT",
    "_ADD_PLAYER_INTERACTIVE_FOCUS_AREA_AT_COORDS",
    "_ADD_PLAYER_INTERACTIVE_FOCUS_PRESET_AT_COORDS",
    "_ADD_PLAYER_INTERACTIVE_FOCUS_PRESET_ON_ENTITY",
    "GET_EVENT_DATA",
    "_GET_ENTITY_ROBBERY_INFO",
    "_GET_NAMED_ROBBERY_SITE_LOCATION",
    "_SUBMIT_SCRIPT_EVENT",
    "_SET_ENTITY_ROBBERY_INFO",
    "_SYNC_GET_DATA_BEST_MATCH",
    "_TAG_RESET_SCOPE_PED_STATES_WITH_EXCEPTIONS",
];

#[test]
fn a_native_that_is_not_available_is_refused_everywhere() {
    let table = crate::table();
    for name in NOT_AVAILABLE {
        let native = named(name);
        assert!(native.denied || native.framework_only, "{name}");
        // Every way a resource can reach it: by domain, by its preparation on the server, and by
        // its layout in the game.
        let domain = crate::domain_name(native.namespace);
        assert!(table.callable(&domain, name).is_err(), "{name}");
        let given: Vec<Value> = native.parameters.iter().map(|_| json!(0)).collect();
        assert!(prepare(native, &given).is_err(), "{name}");
        let mut scratch = Scratch::heap(native.scratch_bytes());
        assert!(marshal(native, &given, &mut scratch).is_err(), "{name}");
    }
}
