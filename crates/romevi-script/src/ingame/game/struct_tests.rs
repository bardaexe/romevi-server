// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Native.Struct` and GUIDs inside an in-game function: what reaches the game's natives, and
//! what the script gets back.

use super::*;

#[test]
fn an_in_game_function_fills_a_struct_and_passes_a_guid() {
    let mut world = World::new(
        r#"
        local Probe = InGameFunction(function()
            local ped = Native.Player.PLAYER_PED_ID()
            local point = Native.Struct(0x1C)
            local ok, back = Native.Misc._GET_RANDOM_POINT_NEAR_COORDS(Vector3(1, 2, 3), point)
            local weapon = Native.Weapon._GET_PED_EQUIPPED_WEAPON_GUID(ped, Native.Out('guid'))
            Native.Weapon.SET_AMMO_IN_CLIP(ped, weapon, 12)
            local nav = Native.Struct(0x78):Set(8, 'vector3', Vector3(1, 2, 3)):Set(0x5C, 'entity', ped)
            Native.Task.TASK_FOLLOW_NAV_MESH_TO_COORD(ped, nav)
            local sent = pcall(Server.Report, point)
            return ok, back == point, point:Get(8, 'vector3'), point.Size, sent
        end)
        Timer.After(0, function()
            Ok, Same, Point, Size, Sent = Probe:Run(Player.Get(1)):Await()
            Point = tostring(Point)
        end)
        "#,
    );
    world.frames(8);
    assert!(world.errors().is_empty(), "{:?}", world.logs);
    assert!(world.global::<bool>("Ok") && world.global::<bool>("Same"));
    assert_eq!(world.global::<String>("Point"), "Vector3(4.0, 5.0, 6.0)");
    assert_eq!(world.global::<i64>("Size"), 0x1C);
    assert!(
        !world.global::<bool>("Sent"),
        "a struct is for natives only"
    );
    let calls = world.natives.calls.lock().unwrap().clone();
    let args = |name: &str| {
        calls
            .iter()
            .find(|(called, _)| called == name)
            .map(|(_, args)| args.clone())
            .unwrap_or_else(|| panic!("{name}: {calls:?}"))
    };
    let ped = json!(format!("{:032X}", 7));
    assert_eq!(args("SET_AMMO_IN_CLIP")[1], json!({ "guid": GUID }));
    assert_eq!(
        args("TASK_FOLLOW_NAV_MESH_TO_COORD")[1],
        json!({ "struct": { "size": 0x78, "set": [
            [8, "vector3", { "x": 1.0, "y": 2.0, "z": 3.0 }],
            [0x5C, "entity", ped],
        ] } })
    );
}

#[test]
fn an_outfit_item_above_2_53_reaches_the_game_unchanged_from_an_in_game_function() {
    // Given by the server to the run, and made in the game: both reach the native's cells whole.
    let mut world = World::new(
        r#"
        local Dress = InGameFunction(function(item)
            Native.Misc._INSERT_OUTFIT_COLLECTION_ITEM(3, item)
            Native.Misc._INSERT_OUTFIT_COLLECTION_ITEM(3, (0x44E21C90 << 32) | 0x1234ABCD)
        end)
        Timer.After(0, function()
            Done = Dress:Run(Player.Get(1), (0x44E21C90 << 32) | 0x1234ABCD):Await() == nil
        end)
        "#,
    );
    world.frames(8);
    assert!(world.errors().is_empty(), "{:?}", world.logs);
    let item = (0x44E2_1C90u64 << 32) | 0x1234_ABCD;
    let calls = world.natives.calls.lock().unwrap().clone();
    let inserts: Vec<_> = calls
        .into_iter()
        .filter(|(name, _)| name == "_INSERT_OUTFIT_COLLECTION_ITEM")
        .collect();
    assert_eq!(inserts.len(), 2, "{inserts:?}");
    let native = romevi_natives::table()
        .find("_INSERT_OUTFIT_COLLECTION_ITEM")
        .unwrap();
    let mut scratch = romevi_natives::Scratch::heap(romevi_natives::SCRATCH_BYTES);
    for (_, args) in inserts {
        // The way into the game is JSON (`romevi_script_plugin::native`).
        let args: Vec<serde_json::Value> =
            serde_json::from_slice(&serde_json::to_vec(&args).unwrap()).unwrap();
        let call = romevi_natives::marshal(native, &args, &mut scratch).unwrap();
        assert_eq!(call.cells(), [3, item]);
    }
}
