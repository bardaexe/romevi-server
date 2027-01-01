// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Streets` from scripts: models kept out of the shared streets.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player};

/// Resources keep models out of the shared streets: by model (`Streets.SetModelAllowed`), and
/// by refusing in `Streets.OnProposed`, which names the model, the kind and the place. A model
/// refused by model is not put to the handlers; a stopped resource's refusals go with it.
#[test]
fn resources_refuse_street_entities_by_model_and_by_event() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "tidy",
        "scripts = ['server.lua']",
        r#"
        Streets.SetModelAllowed(0x1111, false)
        Streets.SetModelAllowed(0x2222, false)
        Streets.SetModelAllowed(0x2222, true)
        assert(not pcall(Streets.SetModelAllowed, 0, false))
        -- By name or by key, the same model.
        Streets.SetModelAllowed('airbus', false)
        Streets.SetModelAllowed('bogan', false)
        Streets.SetModelAllowed(Hash.Model('bogan'), true)
        Streets.OnProposed(function(player, proposal)
            assert(proposal.kind == 'ped' or proposal.kind == 'vehicle')
            assert(proposal.position.z ~= nil)
            -- A car says whether it is parked; someone in a car names the seat.
            if proposal.kind == 'vehicle' then
                assert(proposal.parked == (proposal.model == 0x5555))
                assert(proposal.seat == nil)
            else
                assert(proposal.parked == nil)
                assert(proposal.seat == (proposal.model == 0x4444 and 2 or nil))
            end
            if proposal.model == 0x3333 and proposal.position.x > 100.0 then return false end
        end)
        "#,
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["tidy".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert!(host.street_heard());
    assert!(server.shared.street_model_refused(0x1111));
    assert!(!server.shared.street_model_refused(0x2222));
    let key = romevi_natives::model_key;
    assert!(server.shared.street_model_refused(key("airbus")));
    assert!(!server.shared.street_model_refused(key("bogan")));
    let ambient = |reference: u32, model: u64, x: f32| romevi_session::packet::Ambient {
        reference,
        kind: romevi_session::entity::Kind::Ped.code(),
        model,
        position: [x, 0.0, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 200.0,
        body: 0.0,
        flags: 0,
        seat: None,
        appearance: Default::default(),
    };
    let asked = crate::world::streets::Asked {
        player: romevi_session::PlayerId::new(1),
        connection: 1,
        proposals: vec![
            ambient(1, 0x1111, 0.0),
            ambient(2, 0x2222, 0.0),
            ambient(3, 0x3333, 50.0),
            ambient(4, 0x3333, 150.0),
            romevi_session::packet::Ambient {
                kind: romevi_session::entity::Kind::Vehicle.code(),
                flags: romevi_session::entity::status::PARKED,
                ..ambient(5, 0x5555, 20.0)
            },
            romevi_session::packet::Ambient {
                kind: romevi_session::entity::Kind::Vehicle.code(),
                ..ambient(6, 0x6666, 30.0)
            },
            romevi_session::packet::Ambient {
                seat: Some((6, 2)),
                ..ambient(7, 0x4444, 30.0)
            },
        ],
    };
    host.players(vec![player(1)]);
    let events = server.shared.world(|world| world.street_events(&asked));
    assert_eq!(
        events.iter().map(|(r, _)| *r).collect::<Vec<_>>(),
        [2, 3, 4, 5, 6, 7],
        "a model refused already is not asked about"
    );
    let cancelled: Vec<u32> = events
        .iter()
        .filter(|(_, event)| host.street(event, 1))
        .map(|(r, _)| *r)
        .collect();
    assert_eq!(cancelled, [4]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.stop_all();
    assert!(!server.shared.street_model_refused(0x1111));
    assert!(!host.street_heard());
}

/// Resources keep places clear of the streets' pedestrians (`Streets.AddClearZone`): a circle or
/// a box by name, the same name replacing it, a wrong shape raising. The server keeps them, reads
/// them back by name, and drops them when the resource stops.
#[test]
fn resources_keep_places_clear_by_name_until_they_stop() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "market",
        "scripts = ['server.lua']",
        r#"
        assert(Streets.AddClearZone('square', { center = Vector3(10.0, 20.0, 5.0), radius = 30 }))
        assert(Streets.AddClearZone('square', { center = { x = 10, y = 20, z = 5 }, radius = 40, floor = 0 }))
        assert(Streets.AddClearZone('hall', { low = Vector3(0, 0, 0), high = Vector3(10, 10, 10) }))
        assert(not pcall(Streets.AddClearZone, 'wide', { center = Vector3(0, 0, 0), radius = 501 }))
        assert(not pcall(Streets.AddClearZone, 'flat', { low = Vector3(0, 0, 0), high = Vector3(10, 0, 10) }))
        assert(not pcall(Streets.AddClearZone, 'low', { center = Vector3(0, 0, 0), radius = 5, floor = 9, ceiling = 1 }))
        assert(not pcall(Streets.AddClearZone, 'odd', { center = Vector3(0, 0, 0), radius = 5, high = Vector3(1, 1, 1) }))
        assert(not pcall(Streets.AddClearZone, '', { center = Vector3(0, 0, 0), radius = 5 }))
        assert(not pcall(Streets.AddClearZone, 'none', 5))
        assert(Streets.AddClearZone('gate', { center = Vector3(0, 0, 0), radius = 5 }))
        assert(Streets.RemoveClearZone('gate') == true)
        assert(Streets.RemoveClearZone('gate') == false)
        local zones = Streets.GetClearZones()
        assert(zones.square.center == Vector3(10, 20, 5), tostring(zones.square.center))
        assert(zones.square.radius == 40 and zones.square.floor == 0 and zones.square.ceiling == nil)
        assert(zones.hall.high == Vector3(10, 10, 10) and zones.hall.radius == nil)
        assert(zones.gate == nil)
        "#,
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["market".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let kept = server.shared.street_clear_zones("market");
    let names: Vec<&str> = kept.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["hall", "square"]);
    host.stop_all();
    assert!(server.shared.street_clear_zones("market").is_empty());
}
