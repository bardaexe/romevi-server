// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `World`'s map objects from scripts: read, set and put back by bucket, and the hook in a
//! second resource, with the reporting player and without.

use romevi_session::resource::Event;
use serde_json::{Value, json};

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use crate::world::objects::map::MAP_OBJECT_CHANGED;

const SHOP: &str = r#"
local CASE = Hash.Model('prop_test_case')
Command.Register('shop', function()
    assert(World.SetMapObject(CASE, Vector3(10, 20, 30), { broken = true }))
    assert(World.SetMapObject('prop_test_case', Vector3(15, 20, 30), { looted = true, broken = true }))
    assert(World.SetMapObject(CASE, Vector3(40, 20, 30), { looted = true }, { bucket = 3 }))
    local near = World.GetMapObjects(Vector3(16, 20, 30), 100)
    assert(#near == 2, #near)
    -- Nearest first.
    seen('near', near[1].position.x, near[1].broken, near[1].looted, near[1].model == CASE,
        near[2].position.x, near[2].broken, near[2].looted)
    seen('bucket', #World.GetMapObjects(Vector3(40, 20, 30), 5, { bucket = 3 }),
        #World.GetMapObjects(Vector3(40, 20, 30), 5))
    for _, call in ipairs({
        function() World.GetMapObjects(Vector3(0, 0, 0), 501) end,
        function() World.GetMapObjects(Vector3(0, 0, 0), 0) end,
        function() World.GetMapObjects(Vector3(1e9, 0, 0), 5) end,
        function() World.GetMapObjects(Vector3(0, 0, 0), 5, { area = 1 }) end,
        function() World.SetMapObject(0, Vector3(0, 0, 0), {}) end,
        function() World.SetMapObject(CASE, Vector3(0, 0, 0), { smashed = true }) end,
        function() World.SetMapObject(CASE, Vector3(0, 0, 0), { broken = 'yes' }) end,
        function() World.SetMapObject(CASE, Vector3(0, 0, 0)) end,
        function() World.ResetMapObjects(Vector3(0, 0, 0)) end,
        function() World.ResetMapObjects(nil, nil, { bucket = -1 }) end,
    }) do
        assert(not pcall(call))
    end
    -- Both false puts one back.
    assert(World.SetMapObject(CASE, Vector3(10, 20, 30), { broken = false, looted = false }))
    seen('reset', World.ResetMapObjects(Vector3(15, 20, 30), 1), World.ResetMapObjects(),
        World.ResetMapObjects(nil, nil, { bucket = 3 }))
end)
"#;

const WATCH: &str = r#"
World.OnMapObjectChanged(function(object, player)
    seen('changed', object.position.x, object.broken, object.looted, object.bucket,
        player and player.Id)
end)
"#;

fn host_with(server: &crate::Server, fixture: &Fixture) -> Host {
    let host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["shop".into(), "watch".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host
}

#[test]
fn resources_read_set_and_put_back_the_map_s_objects_by_bucket() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource("shop", "scripts = ['server.lua']", SHOP);
    fixture.resource("watch", "scripts = ['server.lua']", "");
    let mut host = host_with(&server, &fixture);
    host.console("shop").unwrap();
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("near"),
                json!(15.0),
                json!(true),
                json!(true),
                json!(true),
                json!(10.0),
                json!(true),
                json!(false),
            ],
            vec![json!("bucket"), json!(1), json!(0)],
            vec![json!("reset"), json!(1), json!(0), json!(1)],
        ]
    );
    assert!(server.shared.map_objects(0, [0.0; 3], 500.0).is_empty());
}

#[test]
fn the_hook_hears_a_change_with_its_reporter_or_nil() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource("shop", "scripts = ['server.lua']", "");
    fixture.resource("watch", "scripts = ['server.lua']", WATCH);
    let mut host = host_with(&server, &fixture);
    host.players(vec![player(2)]);
    let event = |broken: bool, looted: bool, bucket: u32| {
        Event::new(
            MAP_OBJECT_CHANGED,
            vec![
                json!({"model": 7, "position": [12.5, 0.0, 1.0], "broken": broken,
                "looted": looted, "bucket": bucket}),
            ],
        )
        .unwrap()
    };
    host.lifecycle(&event(true, false, 0), 2);
    host.lifecycle(&event(false, false, 4), 0);
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [
            vec![
                json!("changed"),
                json!(12.5),
                json!(true),
                json!(false),
                json!(0),
                json!(2),
            ],
            vec![
                json!("changed"),
                json!(12.5),
                json!(false),
                json!(false),
                json!(4),
                Value::Null,
            ],
        ]
    );
}

/// Lasting fires from a script: started with a duration (an id), listed, stopped by id and near a
/// place, and refused past the limits or with an option that is not one.
const CAMP: &str = r#"
assert(World.StartFire(Vector3(1, 2, 3)) == true, 'without options, as before')
local done, id = World.StartFire(Vector3(10, 0, 0), nil, { duration = 30 })
assert(done == true and math.type(id) == 'integer', 'an id')
local fires = World.GetFires()
assert(#fires == 1 and fires[1].id == id and fires[1].position.x == 10 and fires[1].owner == nil)
assert(fires[1].secondsLeft > 29 and fires[1].secondsLeft <= 30, fires[1].secondsLeft)
assert(World.StopFire(id) == true and World.StopFire(id) == false)
assert(#World.GetFires() == 0)
World.StartFire(Vector3(20, 0, 0), nil, { duration = 600 })
World.StartFire(Vector3(21, 0, 0), nil, { duration = 1 })
assert(World.StopFiresNear(Vector3(20, 0, 0), 5) == 2)
assert(World.StopFiresNear(Vector3(20, 0, 0), 5, { bucket = 3 }) == 0)
for _, call in ipairs({
    function() World.StartFire(Vector3(0, 0, 0), nil, { duration = 0 }) end,
    function() World.StartFire(Vector3(0, 0, 0), nil, { duration = 601 }) end,
    function() World.StartFire(Vector3(0, 0, 0), nil, { lasting = true }) end,
    function() World.StopFiresNear(Vector3(0, 0, 0), 101) end,
    function() World.StopFiresNear(Vector3(0, 0, 0), 0.1) end,
    function() World.StopFire('one') end,
}) do
    assert(not pcall(call))
end
for _ = 1, 16 do World.StartFire(Vector3(0, 0, 0), nil, { duration = 60 }) end
local ok, why = pcall(World.StartFire, Vector3(0, 0, 0), nil, { duration = 60 })
assert(not ok and tostring(why):find('16'), why)
"#;

#[test]
fn resources_start_list_and_put_out_lasting_fires() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource("camp", "scripts = ['server.lua']", CAMP);
    let host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["camp".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(server.shared.lasting_fires("camp").len(), 16);
    // The resource stops: its fires go out.
    server.shared.resource_stopped("camp");
    assert!(server.shared.lasting_fires("camp").is_empty());
}
