// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Area` as resources use it: real resources started in a runtime, ticked by hand, the players
//! moved by hand.
use romevi_script::{Outbound, Runtime, ScriptPlayer};
use romevi_session::resource::{self, cache::CachedResource};
use std::{collections::BTreeMap, time::Duration};

fn bundle(name: &str, script: &str) -> CachedResource {
    let files = BTreeMap::from([
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']".to_vec(),
        ),
        ("main.lua".to_owned(), script.as_bytes().to_vec()),
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn started(scripts: &[(&str, &str)]) -> Runtime {
    let mut runtime = Runtime::new();
    for (name, script) in scripts {
        runtime.start(&bundle(name, script)).unwrap();
    }
    runtime
}

fn at(id: u64, coords: Option<[f32; 3]>) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("Player{id}"),
        identifier: None,
        coords,
        dead: None,
        admin: false,
        account: None,
        health: None,
    }
}

fn printed(runtime: &mut Runtime) -> Vec<String> {
    runtime
        .drain()
        .into_iter()
        .filter_map(|out| match out {
            Outbound::Log { message, .. } => Some(message),
            _ => None,
        })
        .collect()
}

fn tick(runtime: &mut Runtime, ms: u64) {
    runtime.tick(Duration::from_millis(ms), Duration::from_millis(100));
}

fn clean(runtime: &Runtime) {
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
}

const ZONES: &str = r#"
    local room = Area.CreateBox(Vector3(0, 0, 0), Vector3(10, 10, 4))
    local ball = Area.CreateSphere(Vector3(100, 0, 0), 5)
    local plot = Area.CreatePolygon({ Vector2(200, 0), Vector2(210, 0), Vector2(205, 10) },
        { floor = -1, ceiling = 1 })
    local name = { [room] = 'room', [ball] = 'ball', [plot] = 'plot' }
    Area.OnEntered(function(area, player) print('in ' .. name[area] .. ' ' .. player.Id) end)
    Area.OnLeft(function(area, player) print('out ' .. name[area] .. ' ' .. player.Id) end)
    Command.Register('who', function()
        local ids = {}
        for _, player in ipairs(room:GetPlayers()) do ids[#ids + 1] = player.Id end
        print('room has ' .. table.concat(ids, ',') .. ' ' .. tostring(room:HasPlayer(1)))
        print(#Area.All(), Area.Get(ball.Id) == ball, ball:Contains(Vector3(103, 0, 0)), tostring(plot))
        print(plot:GetShape().kind, #plot:GetShape().corners, room:GetShape().size.x)
        print(ball:Delete(), ball:Delete(), #Area.All(), ball:Contains(Vector3(100, 0, 0)))
    end)
"#;

#[test]
fn areas_tell_their_own_resource_who_comes_and_goes() {
    // `quiet` hears every Area hook, but has no area of its own: it hears nothing.
    let mut runtime = started(&[
        ("zones", ZONES),
        (
            "quiet",
            "Area.OnEntered(function() print('quiet heard') end)",
        ),
    ]);
    runtime.set_players(&[at(1, Some([1.0, 1.0, 0.0])), at(2, None)]);
    tick(&mut runtime, 0);
    assert_eq!(printed(&mut runtime), ["in room 1"]);
    // The same players again: nobody moved, nothing is heard.
    tick(&mut runtime, 10);
    assert!(printed(&mut runtime).is_empty());

    runtime.set_players(&[
        at(1, Some([101.0, 0.0, 0.0])),
        at(2, Some([205.0, 2.0, 0.5])),
    ]);
    tick(&mut runtime, 20);
    assert_eq!(
        printed(&mut runtime),
        ["out room 1", "in ball 1", "in plot 2"]
    );
    runtime.command(0, "who", true).unwrap();
    assert_eq!(
        printed(&mut runtime),
        [
            "room has  false",
            "3 true true Area 3 (polygon)",
            "polygon 3 10.0",
            "true false 2 false",
        ]
    );
    // Player 2 leaves the server: no 'out'.
    runtime.set_players(&[at(1, Some([0.0, 0.0, 0.0]))]);
    tick(&mut runtime, 30);
    assert_eq!(printed(&mut runtime), ["in room 1"]);
    clean(&runtime);
}

#[test]
fn area_mistakes_raise() {
    let mut runtime = started(&[(
        "bad",
        r#"
        local function try(fn) local ok, why = pcall(fn) assert(not ok) print(why) end
        try(function() Area.CreateSphere(Vector3(0, 0, 0), 0) end)
        try(function() Area.CreateBox(Vector3(0, 0, 0), Vector3(1, 1, 1), { heding = 3 }) end)
        try(function() Area.CreatePolygon({ Vector2(0, 0), Vector2(1, 1) }) end)
        try(function() Area.CreatePolygon({ Vector2(0, 0), Vector2(1, 0), Vector2(0, 1) }, { floor = 2, ceiling = 1 }) end)
        "#,
    )]);
    let log = printed(&mut runtime);
    assert!(
        log[0].contains("Area.CreateSphere: argument 2 (radius) must be from"),
        "{log:?}"
    );
    assert!(log[1].contains("Did you mean 'heading'?"), "{log:?}");
    assert!(log[2].contains("3 to 64 corners, not 2"), "{log:?}");
    assert!(
        log[3].contains("floor (2) above its ceiling (1)"),
        "{log:?}"
    );
    clean(&runtime);
}
