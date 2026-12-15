// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The examples check (rule 4) against the brief's own five model examples, which follow it, and
//! examples that break each of its rules.
use romevi_api::{build, docs::Example, examples};

fn example(lua: &str) -> Example {
    Example {
        title: "Do one thing".into(),
        lua: lua.trim_start().into(),
        page: None,
        todo: false,
    }
}

/// Each problem contains its word, in order of the list.
fn assert_finds(problems: &[String], words: &[&str]) {
    for word in words {
        assert!(
            problems.iter().any(|p| p.contains(word)),
            "no problem says `{word}`:\n{problems:#?}"
        );
    }
}

#[test]
fn the_check_keeps_to_the_brief() {
    romevi_server::log::silence();
    let root = romevi_api::root();
    let reference = build::reference(&root, Some(&[])).unwrap();
    let models = [
        (
            "ref:hook/Player.OnJoining",
            "
Player.OnJoining(function(player)
    player:Spawn(Vector3(-990.0, -2700.0, 20.0), 90.0)
end)
",
        ),
        (
            "ref:function/Vehicle.Create",
            "
Command.Register('car', function(player)
    if not player then return end
    local vehicle = Vehicle.Create('airbus', player:GetPosition())
    player:PutInVehicle(vehicle)
end)
",
        ),
        (
            "ref:function/Http.Get",
            "
Command.Register('fetch', function()
    local response = Http.Get('https://example.com/hello.txt'):Await()
    if response.ok then
        print(response.body)
    else
        print('No answer:', response.status, response.error)
    end
end)
",
        ),
        (
            "ref:native/GET_ENTITY_HEALTH",
            "
Player.OnSpawned(function(player)
    player.Native.Ped.CLEAR_PED_BLOOD_DAMAGE(player)
    local health = player.Native.Await.Entity.GET_ENTITY_HEALTH(player)
    print(player.Name, 'has', health, 'health in their game')
end)
",
        ),
        (
            "ref:method/Task:OnReport",
            "
local watchKey = InGameFunction(function(key)
    while true do
        if Key.WasPressed(key) then
            Server.Report({ pressedAt = Timer.Now() })
        end
        Thread.Wait(0)
    end
end)

Player.OnSpawned(function(player)
    watchKey:Run(player, 'E'):OnReport(function(report)
        print(player.Name, 'pressed E at', report.pressedAt)
    end)
end)
",
        ),
        (
            "ref:function/Resource.Import",
            "
Resource.Export('Balance', function(player)
    return 100
end)

Command.Register('balance', function(player)
    if not player then return end
    print(Resource.Import(Resource.Name).Balance(player))
end)
",
        ),
    ];
    for (id, lua) in models {
        let problems = examples::check_example(&reference, id, &example(lua));
        assert!(problems.is_empty(), "{id}: {problems:#?}");
    }

    // A weather the entry's own reference names is allowed there, and nowhere else.
    let rain = example(
        "
Command.Register('rain', function()
    Bucket.Get(1):SetWeather('RAIN')
end)
",
    );
    assert!(examples::check_example(&reference, "ref:method/Bucket:SetWeather", &rain).is_empty());
    assert_finds(
        &examples::check_example(&reference, "ref:function/Bucket.Get", &rain),
        &["'RAIN' is a weather"],
    );

    let server = example(
        "
AddEventHandler('x', function()
    local car = Vehicle.Create('adder', Vector3(100.0, 200.0, 30.0))
    player.Native.Ped.SET_PED_ARMOR(car, 1)
    Native.Ped.SET_PED_ARMOUR(car, 1)
    Player.Gett(1):Spawnn()
    Http.Get('https://elsewhere.net/'):Await()
    car:GiveWeapon('WEAPON_PISTOL')
    print(string.formatt('%d', source)) -- like on ScriptHook ...
end)
",
    );
    assert_finds(
        &examples::check_example(&reference, "ref:function/Thread.Wait", &server),
        &[
            "`AddEventHandler` is a name of the API that was deleted",
            "'adder' is a model",
            "this position is",
            "`player` is not a name",
            "has no `SET_PED_ARMOR` (did you mean `SET_PED_ARMOUR`?)",
            "natives run in a player's game",
            "`Player` has no `Gett`",
            "no class has a method `Spawnn`",
            "web addresses are https://example.com/",
            "'WEAPON_PISTOL' is a weapon",
            "`string.formatt` is not in Lua's library",
            "`source` is a name of the API that was deleted",
            "names another platform",
            "the comment stands for code that is not there",
        ],
    );

    let ingame = example(
        "
local count = 3
local run = InGameFunction(function()
    local ped = Native.Player.PLAYER_PED_ID()
    Native.Entity.GET_ENTITY_COORDS(ped, true, false, 1)
    Native.Ped.GET_ENTITY_HEALTH(ped)
    Player.All()
    print(count)
end)
Key.OnPressed('G', function(player) run:Run(player) end)
",
    );
    assert_finds(
        &examples::check_example(&reference, "ref:function/Key.OnPressed", &ingame),
        &[
            "`Native.Entity.GET_ENTITY_COORDS` takes 2 arguments (entity, alive), not 4",
            "`GET_ENTITY_HEALTH` is in `Native.Entity`, not `Native.Ped`",
            "`Player` is not a name scripts have inside an in-game function",
            "a local of the server script cannot be used inside an in-game function",
            "'G' is a key",
        ],
    );

    assert_finds(
        &examples::check_example(&reference, "ref:function/Thread.Wait", &example("print(1)")),
        &["it has 1 lines"],
    );
}
