// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `player:IsAiming`, `GetAimPosition`, `GetAimTarget`, `Player.OnShot` and `Player.OnAimingAt`:
//! what a resource reads of a player's sample and aim, and what the hooks hand over.

use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use romevi_session::resource::Event;
use romevi_session::{Action, Combat, Gait, Motion, Transform, action};
use serde_json::{Value, json};

/// A server with no players and no background threads.
fn server() -> crate::Server {
    crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

#[test]
fn a_player_s_aim_reads_from_their_sample_and_the_hooks_hand_over_objects() {
    let fixture = Fixture::new();
    let server = server();
    let shared = &server.shared;
    let mut ids = Vec::new();
    // Kept: a member dropped is a connection ended.
    let mut members = Vec::new();
    for name in ["p1", "p2"] {
        let (member, _) = shared
            .join(&format!("JOIN {} guest {name} -", romevi_session::VERSION))
            .unwrap();
        ids.push(member.id);
        members.push(member);
    }
    let (one, two) = (ids[0], ids[1]);
    fixture.resource(
        "sights",
        "scripts = ['server.lua']",
        "Command.Register('read', function(_, args)
            local p = Player.Get(tonumber(args[1]))
            local at = p:GetAimPosition()
            local target = p:GetAimTarget()
            seen('read', p:IsAiming(), at and at.x, target and target.Id)
        end)
        Player.OnShot(function(player, shot)
            seen('shot', player.Id, shot.weapon, shot.origin.z, shot.target and shot.target.Id,
                shot.position and shot.position.x, shot.part)
        end)
        Player.OnAimingAt(function(player, target, previous)
            seen('aiming', player.Id, target and target.Id, previous and previous.Id)
        end)",
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["sights".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    host.players(ids.iter().map(|id| player(id.get())).collect());
    host.console(&format!("read {}", one.get())).unwrap();
    let aiming = Transform::new([0.0; 3], 0.0)
        .unwrap()
        .with_action(Action {
            velocity: [0.0; 3],
            gait: Gait::default(),
            flags: action::AIMING,
        })
        .unwrap()
        .with_combat(Some(Combat {
            aim: Some([4.0, 0.0, 1.0]),
            ..Combat::default()
        }))
        .unwrap();
    shared.world(|world| {
        world.players.get_mut(&one).unwrap().motion = Some(Motion {
            sequence: 1,
            transform: Some(aiming),
        });
        world.seats.get_mut(&one).unwrap().aim = Some(two.get());
    });
    host.console(&format!("read {}", one.get())).unwrap();
    let shot = Event::new(
        crate::world::fights::aim::PLAYER_SHOT,
        vec![
            json!({"weapon": 7, "origin": [0.0, 0.0, 1.0], "direction": [1.0, 0.0, 0.0],
                    "target": two.get(), "position": [4.0, 0.0, 1.0], "bone": 0, "part": null}),
        ],
    )
    .unwrap();
    host.lifecycle(&shot, one.get());
    let aimed = Event::new(
        crate::world::fights::aim::PLAYER_AIMING_AT,
        vec![json!(one.get()), Value::Null, json!(two.get())],
    )
    .unwrap();
    host.lifecycle(&aimed, one.get());
    host.outgoing();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("read"), json!(false), Value::Null, Value::Null],
            vec![json!("read"), json!(true), json!(4.0), json!(two.get())],
            vec![
                json!("shot"),
                json!(one.get()),
                json!(7),
                json!(1.0),
                json!(two.get()),
                json!(4.0),
                Value::Null,
            ],
            vec![
                json!("aiming"),
                json!(one.get()),
                Value::Null,
                json!(two.get())
            ],
        ]
    );
}
