// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map's props from an in-game function: what `MapProp.FindNear` asks the game, what it
//! gives back, and the arguments it refuses.

use super::*;

#[test]
fn the_props_come_back_as_vectors_with_their_model_and_distance() {
    let mut world = World::new(
        r#"
        local Find = InGameFunction(function()
            local props = MapProp.FindNear(Vector3(10, 20, 30), 25, { 'prop_am_atm_fleeca_01a', 99 })
            local first, second = props[1], props[2]
            return #props, first.model, tostring(first.position), tostring(first.rotation), first.distance,
                second.model, second.rotation == nil
        end)
        Thread.Create(function() Results = { Find:Run(1):Await() } end)
        "#,
    );
    world.frames(4);
    let results: Vec<String> = world
        .global::<mlua::Table>("Results")
        .sequence_values::<mlua::Value>()
        .map(|value| format!("{:?}", value.unwrap()))
        .collect();
    assert_eq!(results.len(), 7, "{results:?} {:?}", world.logs);
    assert_eq!(results[0], "Integer(2)");
    assert_eq!(results[1], "Integer(7)");
    assert!(results[2].contains("1.0, 2.0, 3.0"), "{results:?}");
    assert!(results[3].contains("0.0, 0.0, 90.0"), "{results:?}");
    assert_eq!(results[4], "Number(1.5)");
    assert_eq!(results[5], "Integer(-2)");
    assert_eq!(results[6], "Boolean(true)");
    let calls = world.natives.calls.lock().unwrap();
    let (_, args) = calls
        .iter()
        .find(|(name, _)| name == "mapProps")
        .expect("the game was asked");
    let key = romevi_natives::model_key("prop_am_atm_fleeca_01a") as i64;
    assert_eq!(
        *args,
        vec![
            json!(10.0),
            json!(20.0),
            json!(30.0),
            json!(25.0),
            json!([key, 99])
        ]
    );
}

#[test]
fn wrong_arguments_and_a_second_search_in_one_frame_are_refused() {
    let mut world = World::new(
        r#"
        local Try = InGameFunction(function(case)
            if case == 1 then MapProp.FindNear(Vector3(0, 0, 0), 0, 'a') end
            if case == 2 then MapProp.FindNear(Vector3(0, 0, 0), 51, 'a') end
            if case == 3 then MapProp.FindNear(Vector3(0, 0, 0), 5, {}) end
            if case == 4 then MapProp.FindNear(Vector3(0, 0, 0), 5, '') end
            if case == 5 then
                local many = {}
                for index = 1, 17 do many[index] = index end
                MapProp.FindNear(Vector3(0, 0, 0), 5, many)
            end
            if case == 6 then MapProp.FindNear('here', 5, 'a') end
            if case == 7 then
                MapProp.FindNear(Vector3(0, 0, 0), 5, 'a')
                MapProp.FindNear(Vector3(0, 0, 0), 5, 'a')
            end
        end)
        Why = {}
        for case = 1, 7 do
            Try:Run(1, case):Then(nil, function(error) Why[case] = error end)
        end
        "#,
    );
    world.frames(4);
    let why: Vec<String> = world
        .global::<mlua::Table>("Why")
        .sequence_values()
        .collect::<mlua::Result<_>>()
        .unwrap();
    let expected = [
        "radius) must be more than 0",
        "radius) must be more than 0",
        "1 to 16 models",
        "model's name or its 64-bit key",
        "1 to 16 models",
        "position",
        "call it less often",
    ];
    assert_eq!(why.len(), expected.len(), "{why:?} {:?}", world.logs);
    for (error, wanted) in why.iter().zip(expected) {
        assert!(error.contains(wanted), "{error} lacks {wanted}");
    }
}
