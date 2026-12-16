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
        "script 'server.lua'",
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
    let key = romevi_session::natives::model_key;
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
