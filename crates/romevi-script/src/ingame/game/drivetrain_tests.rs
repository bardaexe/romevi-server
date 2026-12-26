// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A car's engine speed and gears from an in-game function: what `Drivetrain.Read` asks the
//! game, what it gives back, and what it refuses.

use super::*;

#[test]
fn a_car_s_drivetrain_comes_back_as_a_table_and_anything_else_as_nil() {
    let mut world = World::new(
        r#"
        local Read = InGameFunction(function()
            local car = Native.Vehicle.GET_CLOSEST_VEHICLE(Vector3(0, 0, 0), 10.0, 0, 0)
            local read = Drivetrain.Read(car)
            local again = Drivetrain.Read(car)
            local ped = Drivetrain.Read(Native.Player.PLAYER_PED_ID())
            return read.rpm, read.gear, read.nextGear, read.gears, again.gear, ped == nil
        end)
        Thread.Create(function() Results = { Read:Run(1):Await() } end)
        "#,
    );
    world.frames(4);
    let results: Vec<String> = world
        .global::<mlua::Table>("Results")
        .sequence_values::<mlua::Value>()
        .map(|value| format!("{:?}", value.unwrap()))
        .collect();
    assert_eq!(
        results,
        [
            "Number(0.5)",
            "Integer(2)",
            "Integer(3)",
            "Integer(6)",
            "Integer(2)",
            "Boolean(true)"
        ],
        "{:?}",
        world.logs
    );
    let calls = world.natives.calls.lock().unwrap();
    let reads = calls
        .iter()
        .filter(|(name, _)| name == "drivetrain")
        .count();
    // The second read of the car in the same frame is answered without the game.
    assert_eq!(reads, 2);
}

#[test]
fn a_ninth_vehicle_in_a_frame_and_what_is_not_a_handle_are_refused() {
    let mut world = World::new(
        r#"
        local Try = InGameFunction(function(case)
            if case == 1 then Drivetrain.Read(7) end
            if case == 2 then
                for flags = 0, 8 do
                    Drivetrain.Read(Native.Vehicle.GET_CLOSEST_VEHICLE(Vector3(0, 0, 0), 10.0, 0, flags))
                end
            end
        end)
        Why = {}
        for case = 1, 2 do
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
    let expected = ["must be a vehicle's handle", "call it less often"];
    assert_eq!(why.len(), expected.len(), "{why:?} {:?}", world.logs);
    for (error, wanted) in why.iter().zip(expected) {
        assert!(error.contains(wanted), "{error} lacks {wanted}");
    }
}
