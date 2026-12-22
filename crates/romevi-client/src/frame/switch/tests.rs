// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::collections::BTreeSet;

use serde_json::Value;

use super::cover;
use super::inventory::PARTS;
use super::player::{Call, ped_back, screen_back};

/// Every call is a native of the table that takes its arguments.
fn check(calls: &[Call]) {
    let table = romevi_natives::table();
    for (native, args) in calls {
        let found = table
            .find(native.name())
            .unwrap_or_else(|| panic!("{} is not in the table", native.name()));
        romevi_natives::prepare(found, args)
            .unwrap_or_else(|error| panic!("{}: {error}", native.name()));
    }
}

fn names(calls: &[Call]) -> Vec<&'static str> {
    calls.iter().map(|(native, _)| native.name()).collect()
}

#[test]
fn the_player_is_put_back_with_natives_of_the_table() {
    let ped = crate::game::entity(0xA1);
    let calls = ped_back(&ped, Some(200));
    check(&calls);
    assert_eq!(
        names(&calls),
        [
            "_REMOVE_ALL_PED_AMMO",
            "SET_PED_ARMOUR",
            "CLEAR_PLAYER_WANTED_LEVEL",
            "SET_ENTITY_INVINCIBLE",
            "SET_ENTITY_VISIBLE",
            "SET_ENTITY_COLLISION",
            "RESET_ENTITY_ALPHA",
            "CLEAR_PED_TASKS_IMMEDIATELY",
            "CLEAR_PED_BLOOD_DAMAGE",
            "DETACH_ENTITY",
            "SET_ENTITY_HEALTH",
        ]
    );
    // No maximum read: the health is left as it is.
    assert!(!names(&ped_back(&ped, None)).contains(&"SET_ENTITY_HEALTH"));
}

#[test]
fn the_screen_is_put_back_with_natives_of_the_table() {
    let calls = screen_back();
    check(&calls);
    assert_eq!(
        names(&calls),
        [
            "RENDER_SCRIPT_CAMS",
            "ANIMPOSTFX_STOP_ALL",
            "CLEAR_TIMECYCLE_MODIFIER",
            "SET_TIME_SCALE",
            "CLEAR_FOCUS",
            "CLEAR_GPS_PLAYER_WAYPOINT",
        ]
    );
}

#[test]
fn the_cover_fades_under_its_own_owner() {
    assert_eq!(
        romevi_game::ui::list_menu::joaat("romevi_switch_cover"),
        cover::COVER_OWNER
    );
    let (out, out_args) = cover::fade_out();
    let (back, back_args) = cover::fade_in();
    check(&[(out, out_args.clone()), (back, back_args.clone())]);
    assert_eq!(out_args[0], Value::from(cover::COVER_OWNER));
    assert_eq!(back_args[0], Value::from(cover::COVER_OWNER));
}

#[test]
fn the_cover_names_the_next_server() {
    assert_eq!(cover::joining("Vice")[0], "Joining Vice");
    assert_eq!(
        cover::restarting("Vice")[0],
        "Restarting the game to join Vice"
    );
}

#[test]
fn every_part_has_its_own_name() {
    let names: BTreeSet<&str> = PARTS.iter().map(|part| part.name).collect();
    assert_eq!(names.len(), PARTS.len());
}
