// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Each index the game bounds only from above with a signed compare is held to its least value
//! (`docs/design/NATIVES-TRACED.md`, batch 44): its native, parameter and bound, refused one
//! below and kept at the bound, on the server and again in the game, with no upper limit added.

use serde_json::json;

use crate::index_limit_tests::{given, named};
use crate::{Kind, SIGNED_LIMITS, Scratch, marshal, prepare};

/// `(native, parameter, least)` for every limit, in the file's order.
const HELD: &[(&str, &str, f64)] = &[
    ("SET_AUDIO_FLAG", "flag", 0.0),
    ("_SET_CHARACTER_STAT_VALUE", "stat", 0.0),
    ("_GET_CHARACTER_STAT_VALUE", "stat", 0.0),
    ("VI_SET_PED_VITAL", "index", 0.0),
    ("_FORCE_SET_PED_ARMOUR_ON_BODY_PART", "bodyPart", 0.0),
    ("_DAMAGE_OBJECT_FRAGMENT_BY_INDEX", "index", 0.0),
    ("_START_WATCHING_SCRIPT_ITEM", "slot", 0.0),
    ("_STOP_WATCHING_SCRIPT_ITEM", "slot", 0.0),
    ("_INVENTORY_FIND_GUID_AT_SLOT", "slotId", 0.0),
    ("_ITEMDATABASE_GET_ITEM_SHOP_OVERRIDE_INFO", "index", 0.0),
    ("_SC_INBOX_RETRIEVE_MESSAGE_AT_INDEX", "index", 0.0),
    ("SPAWNPOINTS_GET_SEARCH_RESULT", "index", 0.0),
    ("_GET_VEHICLE_PROP_SET", "scope", 0.0),
    ("_GET_IS_UI_LIST_MENU_ITEM_ENABLED", "menuItem", 0.0),
    (
        "_GET_TRAIN_MODEL_FROM_TRAIN_CONFIG_BY_CAR_INDEX",
        "trainCarIndex",
        0.0,
    ),
    ("SET_BINK_MOVIE_AUDIO_FRONTEND", "binkMovie", -1.0),
    ("SET_BINK_MOVIE_TIME", "binkMovie", -1.0),
    ("SET_BINK_MOVIE_VOLUME", "binkMovie", -1.0),
    ("_ATTACH_BINK_MOVIE_TO_ENTITY", "binkMovie", -1.0),
    (
        "_ATTACH_BINK_MOVIE_TO_ENTITY_RENDER_TARGET",
        "binkMovie",
        -1.0,
    ),
    ("_GET_BINK_MOVIE_LOAD_STATE", "binkMovie", -1.0),
    ("_SET_ENTITY_BINK_MOVIE_AUDIO", "binkMovie", -1.0),
    ("PLAY_BINK_MOVIE", "binkMovie", -1.0),
    ("DRAW_BINK_MOVIE", "binkMovie", -1.0),
    ("STOP_BINK_MOVIE", "binkMovie", -1.0),
    ("_PAUSE_BINK_MOVIE", "binkMovie", -1.0),
    ("GET_CAM_SPLINE_NODE_PHASE", "binkMovie", -1.0),
];

#[test]
fn every_signed_index_is_held_to_its_least_value() {
    assert_eq!(SIGNED_LIMITS.len(), HELD.len());
    for (limit, &(native, parameter, least)) in SIGNED_LIMITS.iter().zip(HELD) {
        assert_eq!(limit.native, native);
        let own = &named(native).parameters[limit.parameter];
        assert_eq!(own.name, parameter, "{native}");
        assert_eq!(
            own.kind,
            Kind::Int32,
            "{native}.{parameter}: a whole number"
        );
        assert_eq!(
            (limit.minimum, limit.maximum),
            (Some(least), None),
            "{native}"
        );
        assert!(named(native).refusal().is_none(), "{native} is callable");
    }
}

#[test]
fn a_value_below_the_least_is_refused_and_the_least_and_large_values_kept() {
    // The game's own upper check stays; a large index is the game's to refuse.
    const LARGE: f64 = 1_000_000.0;
    for limit in SIGNED_LIMITS {
        let native = named(limit.native);
        let at = limit.parameter;
        let least = limit.minimum.unwrap();
        for kept in [least, LARGE] {
            assert!(
                prepare(native, &given(native, at, kept)).is_ok(),
                "{} {kept}",
                limit.native
            );
        }
        for past in [least - 1.0, f64::from(i32::MIN)] {
            let error = prepare(native, &given(native, at, past)).unwrap_err();
            assert!(
                error.contains("may not be"),
                "{} {past}: {error}",
                limit.native
            );
            // The game refuses what a forged wire gives, signed or in its unsigned form.
            let unsigned = f64::from(past as i32 as u32);
            for forged in [past, unsigned] {
                let mut wire = prepare(native, &given(native, at, least)).unwrap();
                wire[at] = json!(forged);
                let mut scratch = Scratch::heap(native.scratch_bytes());
                assert!(
                    marshal(native, &wire, &mut scratch).is_err(),
                    "{} {forged}",
                    limit.native
                );
            }
        }
    }
}
