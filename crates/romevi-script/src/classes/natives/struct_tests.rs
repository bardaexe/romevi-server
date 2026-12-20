// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Native.Struct` and GUIDs from a server script: what goes on the wire, what comes back, and
//! the mistakes that raise where the script made them.

use super::tests::{PED, calls, joined, logs, started};
use serde_json::json;
use std::time::Duration;

/// A `_GET_RANDOM_POINT_NEAR_COORDS` answer: true, and the struct with a point at offset 8.
fn point_answer() -> Vec<serde_json::Value> {
    let mut bytes = [0u8; 0x1C];
    for (at, value) in [(8, 4.0f32), (12, 5.0), (16, 6.0)] {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    vec![json!(true), json!({ "struct": hex })]
}

#[test]
fn a_struct_goes_as_its_fields_and_comes_back_as_the_game_left_it() {
    let mut runtime = started(
        r#"
        Command.Register('go', function()
            local player = Player.Get(3)
            local nav = Native.Struct(0x78)
            nav:Set(0x08, 'vector3', Vector3(1, 2, 3)):Set(0x18, 'float', 2.0):Set(0x20, 'int', -1)
            nav:Set(0x5C, 'entity', player)
            print(nav.Size .. ' ' .. tostring(nav:Get(0x18, 'float')) .. ' ' .. tostring(nav))
            player.Native.Task.TASK_FOLLOW_NAV_MESH_TO_COORD(player, nav)
            local area = Native.Struct(0x20, 0xD6B16E1E):Set(0x08, 'hash', 'crime')
            player.Native.Misc._CREATE_SCRIPT_AREA(1, area, 0)
            Timer.After(0, function()
                local point = Native.Struct(0x1C)
                local ok, back = player.Native.Await.Misc._GET_RANDOM_POINT_NEAR_COORDS(Vector3(1, 2, 3), point)
                print(tostring(ok) .. ' ' .. tostring(back == point) .. ' ' .. tostring(point:Get(8, 'vector3')))
                print(tostring(point:Get(0, 'int')) .. ' ' .. tostring(point:Get(0x0C, 'entity')))
            end)
        end)
        "#,
    );
    joined(&mut runtime);
    runtime.drain();
    runtime.command(0, "go", true).unwrap();
    let out = runtime.drain();
    assert_eq!(logs(&out), ["120 2.0 Native.Struct(120)"]);
    let sent: Vec<_> = out
        .into_iter()
        .filter_map(|out| match out {
            crate::Outbound::Native { args, .. } => Some(args),
            _ => None,
        })
        .collect();
    assert_eq!(
        sent[0][1],
        json!({ "struct": { "size": 0x78, "set": [
            [0x08, "vector3", { "x": 1.0, "y": 2.0, "z": 3.0 }],
            [0x18, "float", 2.0],
            [0x20, "int", -1],
            [0x5C, "entity", { "player": 3 }],
        ] } })
    );
    // A hash field's name is hashed before it leaves.
    let class = 0xD6B1_6E1Eu32;
    let crime = romevi_natives::joaat("crime");
    assert_eq!(
        sent[1][1],
        json!({ "struct": { "size": 0x20, "class": class, "set": [[0x08, "hash", crime]] } })
    );
    runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
    let awaited = calls(&mut runtime);
    assert_eq!(awaited[0].2[1], json!({ "struct": { "size": 0x1C } }));
    assert!(runtime.native_result(3, awaited[0].0, None, &point_answer()));
    runtime.tick(Duration::from_millis(20), Duration::from_millis(50));
    assert_eq!(
        logs(&runtime.drain()),
        [
            "true true Vector3(4.0, 5.0, 6.0)",
            // 16 bytes from 0x0C, the low 8 first: read as the game reads a GUID.
            "0 Handle 000000000000000040C0000040A00000 (player 3)"
        ]
    );
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn a_guid_comes_back_as_a_handle_and_goes_to_the_native_that_reads_one() {
    let mut runtime = started(
        r#"
        Command.Register('go', function()
            Timer.After(0, function()
                local player = Player.Get(3)
                local weapon = player.Native.Await.Weapon._GET_PED_EQUIPPED_WEAPON_GUID(player, Native.Out('guid'))
                player.Native.Weapon.SET_AMMO_IN_CLIP(player, weapon, 12)
                player.Native.Weapon.SET_AMMO_IN_CLIP(player, player, 12)
            end)
        end)
        "#,
    );
    joined(&mut runtime);
    runtime.drain();
    runtime.command(0, "go", true).unwrap();
    runtime.tick(Duration::from_millis(10), Duration::from_millis(50));
    let asked = calls(&mut runtime);
    assert_eq!(asked[0].2[1], json!({ "out": "guid" }));
    assert!(runtime.native_result(3, asked[0].0, None, &[json!(PED)]));
    runtime.tick(Duration::from_millis(20), Duration::from_millis(50));
    let sent = calls(&mut runtime);
    assert_eq!(sent[0].2[1], json!({ "guid": PED }));
    // An API object is resolved by the game, as for an entity parameter.
    assert_eq!(sent[1].2[1], json!({ "guid": { "player": 3 } }));
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

#[test]
fn a_struct_s_mistakes_raise_where_the_script_made_them() {
    for (script, expected) in [
        (
            "Native.Struct(0)",
            "argument 1 (size) must be a whole number from 1 to 512",
        ),
        ("Native.Struct(513)", "from 1 to 512"),
        (
            "Native.Struct(8, {})",
            "argument 2 (class) must be a hash or a name",
        ),
        (
            "Native.Struct(8):Set(6, 'int', 1)",
            "a 4-byte int at 6 is past the struct's 8 bytes",
        ),
        (
            "Native.Struct(8):Set(8, 'int', 1)",
            "argument 1 (offset) must be a whole number from 0 to 7",
        ),
        (
            "Native.Struct(8):Set(0, 'word', 1)",
            "argument 2 (kind) must be 'int'",
        ),
        (
            "Native.Struct(8):Set(0, 'int', 1.5)",
            "is not a int field's value",
        ),
        ("Native.Struct(8).Set(0, 'int', 1)", "call it with a colon"),
        ("Native.Struct(8).Bytes", "Native.Struct has no 'Bytes'"),
        ("Native.Struct(8):Get(4, 'int64')", "past the struct"),
        (
            "api_player().Native.Task.TASK_FOLLOW_NAV_MESH_TO_COORD(api_player(), Native.Struct(0x78):Set(0x70, 'int64', 1))",
            "pointer field",
        ),
        (
            "api_player().Native.Misc._CREATE_SCRIPT_AREA(1, Native.Struct(0x20), 0)",
            "needs a class",
        ),
        (
            "api_player().Native.Weapon.SET_AMMO_IN_CLIP(api_player(), 'text', 12)",
            "never a string",
        ),
        (
            "Native.Out('handle')",
            "'entity', 'guid' or a number of cells",
        ),
        (
            "api_player().Native.Struct",
            "Native.Struct is on the global Native",
        ),
    ] {
        let mut runtime = started(&format!(
            "function api_player() return Player.Get(3) end\n\
             Command.Register('go', function() local _ = {script} end)"
        ));
        joined(&mut runtime);
        runtime.drain();
        let error = runtime.command(0, "go", true).unwrap_err().to_string();
        assert!(
            error.contains(expected) && error.contains("main.lua"),
            "{script}: {error}"
        );
    }
}
