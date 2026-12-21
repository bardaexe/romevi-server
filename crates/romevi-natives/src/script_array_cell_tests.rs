// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The natives that read the script array already in the cell they are given (batch 48 of
//! `docs/design/NATIVES-TRACED.md`): refused, as a resource's buffer holds no array.

use crate::index_limit_tests::named;

/// Natives whose worker reads the array a cell already holds before it makes one (the count at
/// `+0x08` and the capacity at `+0x0C` of `[cell]`, or `[cell]` handed to an element adder),
/// with or without a null test first: a zeroed buffer faults, and a text's bytes would choose
/// where the game writes. The last four take the array object itself in a one-cell `Any`.
const SCRIPT_ARRAY_CELL_READERS: &[&str] = &[
    "ITEMDATABASE_FILLOUT_ACQUIRE_COST",
    "_DOES_VEHICLE_MODEL_HAVE_ANY_TAG",
    "_FIND_CLOSEST_LOCATIONS_OF_TYPE",
    "_FIND_CLOSEST_LOCATIONS_OF_TYPE_WITH_FLAGS",
    "_GET_ALL_INVENTORY_ITEMS_FOR_SLOT",
    "_GET_ALL_STORED_VEHICLE_STATES",
    "_GET_ALL_VALUES_FOR_PLAYER_CHARACTER_CATEGORY",
    "_GET_ALL_VEHICLE_MODEL_TAGS",
    "_GET_ALL_VEHICLE_PARTS_IN_GROUP",
    "_GET_ALL_VEHICLE_TAGS",
    "_GET_ALL_ZONES_OF_TYPE_AT_COORD",
    "_GET_AMMO_TYPES_FOR_WEAPON_ITEM",
    "_GET_AMMO_TYPES_FOR_WEAPON_TYPE",
    "_GET_AVAILABLE_LOCAL_PHOTOS",
    "_GET_AVAILABLE_VEHICLE_WEAPONS_FOR_PED",
    "_GET_EQUIPPED_ITEM_KIT_DATA_FOR_OUTFIT_COLLECTION",
    "_GET_GAME_MODE_CONFIG_HASHES",
    "_GET_GARMENT_CATEGORY_AND_CONFLICTS",
    "_GET_IDENTIFIERS_OF_KIT_ATTRIBUTE",
    "_GET_INBOX_REWARDS",
    "_GET_INCLUDED_ITEMS_OF_KIT",
    "_GET_INVENTORY_ITEMS_OF_VEHICLE",
    "_GET_KIT_PROPERTY_VALUES",
    "_GET_LAST_COMPLETED_SORTED_LIST_OF_PHOTOS",
    "_GET_MAX_AMMO_IN_CLIP_FOR_ITEM",
    "_GET_MODEL_ITEMS",
    "_GET_MODEL_ITEM_KEYS",
    "_GET_MODIFICATIONS_OF_WEAPON_ITEM",
    "_GET_MODIFIER_ITEM_KEYS",
    "_GET_MODIFIER_KEYS_OF_OBJECT",
    "_GET_MODIFIER_KEYS_OF_WEAPON",
    "_GET_MODIFIER_TAGS",
    "_GET_MOD_ITEMS_IN_SLOT_ON_VEHICLE",
    "_GET_MOD_ITEMS_ON_VEHICLE",
    "_GET_MOD_KIT_ITEMS",
    "_GET_MOD_SLOTS_FOR_VEHICLE",
    "_GET_POSSIBLE_PRESETS_FOR_VEHICLE",
    "_GET_POSSIBLE_PRESETS_FOR_VEHICLE_ITEM",
    "_GET_PREDEFINED_WEAPON_AMMO_ITEMS",
    "_GET_RADAR_BLIPS_BY_CATEGORY",
    "_GET_ROAD_SPAWN_SEARCH_RESULTS",
    "_GET_ROLE_ITEMS_IN_INVENTORY",
    "_GET_SHOP_TYPES_FOR_MOD_ITEM",
    "_GET_SHOP_TYPES_FOR_VEHICLE_ITEM",
    "_GET_SHOP_VEHICLE_PRESETS",
    "_GET_VEHICLE_CHILD_MOD_ITEMS",
    "_GET_VEHICLE_MODEL_SLOT_ITEMS",
    "_INVENTORY_GET_INVENTORY_ITEM_COMPATIBLE_SLOTS",
    "_INVENTORY_GET_INVENTORY_ITEM_FIT_SLOT",
    "_ITEMDATABASE_GET_ITEM_SUBSETS",
    "_ITEMDATABASE_GET_ITEM_SUBSET_ENTRIES",
    "_QUERY_DATA_ITEM_GET_TAGS",
    "_ROPE_GET_ENTITY_ROPES",
    "_ROPE_GET_WORLD_ROPES",
    "_SC_INBOX_ADD_CATEGORY_HASHES_TO_LIST",
    "_SC_INBOX_RETRIEVE_MESSAGE_ITEMS",
    "_STATUS_OF_LOAD_ALL_GALLERY_PHOTOS",
    "_TALLY_GET_COLLECTABLES_IN_GROUP",
    "_TRY_GET_LOCATION_MEDIA_INFO",
    "_TRY_GET_MATCHING_DISPLAY_MEDIA",
    "_TUTORIAL_GET_DATA",
];

#[test]
fn the_natives_that_read_a_script_array_in_their_cell_are_refused() {
    assert_eq!(SCRIPT_ARRAY_CELL_READERS.len(), 61);
    for name in SCRIPT_ARRAY_CELL_READERS {
        let native = named(name);
        assert!(native.denied, "{name}");
        assert!(native.refusal().is_some(), "{name}");
    }
}
