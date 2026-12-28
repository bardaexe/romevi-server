// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::Duration;

use romevi_link::Connection;
use romevi_session::packet::{Hit, ToServer};
use romevi_session::{Action, Combat, Pushed, Ride, Transform, action};

use crate::{Server, ServerOptions};

const PISTOL: u32 = 0x6370_1876;

fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0)
        .unwrap()
        .with_action(Action::default())
        .unwrap()
        .with_combat(Some(Combat {
            weapon: PISTOL,
            health: 200,
            max_health: 200,
            aim: None,
        }))
        .unwrap()
}

/// The next order `damage` or `refused` on a push stream.
fn order(stream: &romevi_link::Listener) -> (String, serde_json::Value) {
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < until {
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(100))
            && let Some(event) = crate::heard::orders(packets).into_iter().find(|event| {
                event.name == romevi_session::order::DAMAGE
                    || event.name == romevi_session::order::REFUSED
            })
        {
            return (event.name, event.args[0].clone());
        }
    }
    panic!("no order came");
}

#[test]
fn a_resource_sets_a_player_s_health_and_the_games_are_ordered_it() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let mut game = Connection::join(server.local_addr().unwrap(), "player", "").unwrap();
    game.report_loaded(0).unwrap();
    game.synchronize_waiting(
        0,
        1,
        Some(pose(0.0)),
        &[],
        std::time::Duration::from_secs(5),
    )
    .unwrap();
    let stream = game.listen().unwrap();
    let id = game.player_id;
    assert!(
        server
            .shared
            .set_player_health(romevi_session::PlayerId::new(999), 50.0)
            .is_err()
    );
    // Down to 60, then up to all of it (200, the most) at once: a resource's word is not
    // held to the regeneration limit, and the game's reports sent before it had the order
    // do not undo it.
    for (set, health) in [(60.0, 60.0), (5000.0, 200.0)] {
        server.shared.set_player_health(id, set).unwrap();
        let (name, order) = order(&stream);
        assert_eq!(name, romevi_session::order::DAMAGE);
        assert_eq!(
            (order["health"].as_f64(), order["dead"].as_bool()),
            (Some(health), Some(false))
        );
        assert_eq!(order["attacker"], 0);
        game.synchronize_waiting(
            0,
            2,
            Some(
                pose(0.0)
                    .with_combat(Some(Combat {
                        weapon: PISTOL,
                        health: 100,
                        max_health: 200,
                        aim: None,
                    }))
                    .unwrap(),
            ),
            &[],
            std::time::Duration::from_secs(5),
        )
        .unwrap();
        let lobby = server.shared.lobby.lock().unwrap();
        assert_eq!(f64::from(lobby.seats[&id].standing.health().0), health);
    }
    // At 0 they die, and the dead are not set.
    server.shared.set_player_health(id, 0.0).unwrap();
    let (_, order) = order(&stream);
    assert_eq!(order["dead"], true);
    assert!(server.shared.set_player_health(id, 100.0).is_err());
}

#[test]
fn a_hit_the_server_takes_is_ordered_to_both_games_until_the_victim_dies() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let mut shooter = Connection::join(address, "shooter", "").unwrap();
    let mut victim = Connection::join(address, "victim", "").unwrap();
    let mut sequence = 0;
    for (client, x) in [(&mut shooter, 0.0), (&mut victim, 10.0)] {
        client.report_loaded(0).unwrap();
        sequence += 1;
        client
            .synchronize_waiting(
                0,
                sequence,
                Some(pose(x)),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap();
    }
    // The shooter's view lists the victim: it is in view, and told of it.
    sequence += 1;
    shooter
        .synchronize_waiting(
            0,
            sequence,
            Some(pose(0.0)),
            &[],
            std::time::Duration::from_secs(5),
        )
        .unwrap();
    let (shooter_stream, victim_stream) = (shooter.listen().unwrap(), victim.listen().unwrap());
    let shoot = |shooter: &mut Connection, target: u64, x: f32| {
        shooter
            .push(&ToServer::Shot {
                seen: server.shared.clock(),
                weapon: PISTOL,
                origin: [0.0, 0.0, 1.0],
                direction: [1.0, 0.0, 0.0],
                hit: Some(Hit {
                    target,
                    point: [x, 0.0, 1.0],
                    bone: 0,
                }),
                shooter: None,
                pull: 0,
            })
            .unwrap();
    };
    let target = victim.player_id.get();
    // A hit 10 m beside where the victim is: refused, and only the shooter is told.
    shoot(&mut shooter, target, 20.0);
    let (name, refused) = order(&shooter_stream);
    assert_eq!(name, romevi_session::order::REFUSED);
    assert_eq!(refused["code"], 4);
    // A pistol takes 25 points of 100: 50 of the victim's 200.
    shoot(&mut shooter, target, 10.0);
    for stream in [&victim_stream, &shooter_stream] {
        let (name, damage) = order(stream);
        assert_eq!(name, romevi_session::order::DAMAGE);
        assert_eq!(damage["health"], 150.0);
        assert_eq!(damage["dead"], false);
        assert_eq!(damage["attacker"], shooter.player_id.get());
    }
    for left in [100.0, 50.0, 0.0] {
        shoot(&mut shooter, target, 10.0);
        let (_, damage) = order(&victim_stream);
        assert_eq!(damage["health"], left);
        assert_eq!(damage["dead"], left == 0.0);
    }
    // Dead: hits on it are refused. (The shooter's stream carried the damage orders
    // before it.)
    shoot(&mut shooter, target, 10.0);
    loop {
        let (name, refused) = order(&shooter_stream);
        if name == romevi_session::order::REFUSED {
            assert_eq!(refused["code"], 3);
            break;
        }
    }
}

/// `SKEL_Head`'s tag in this game.
const SKEL_HEAD: u32 = 0x34C5_3E77;

#[test]
fn hits_are_put_to_resources_with_the_bone_and_the_part_and_the_last_one_kills() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let mut shooter = Connection::join(address, "shooter", "").unwrap();
    let mut victim = Connection::join(address, "victim", "").unwrap();
    for (sequence, (client, x)) in [(&mut shooter, 0.0), (&mut victim, 10.0)]
        .into_iter()
        .enumerate()
    {
        client.report_loaded(0).unwrap();
        client
            .synchronize_waiting(
                0,
                sequence as u32 + 1,
                Some(pose(x)),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap();
    }
    let member = {
        let lobby = server.shared.lobby.lock().unwrap();
        crate::app::Requester {
            id: shooter.player_id,
            connection: lobby.seats[&shooter.player_id].connection,
        }
    };
    let target = victim.player_id.get();
    let shoot = |bone: u32| {
        let claim = crate::world::fights::Claim {
            seen: server.shared.clock(),
            weapon: PISTOL,
            origin: [0.0, 0.0, 1.0],
            direction: [1.0, 0.0, 0.0],
            hit: Some(Hit {
                target,
                point: [10.0, 0.0, 1.0],
                bone,
            }),
            shooter: None,
            pull: 0,
        };
        let (moment, window) = (server.shared.moment(), server.shared.rewind_window());
        let sight = server.shared.sight_settings();
        server
            .shared
            .world(|world| {
                let rules = Default::default();
                world.shot(&member, claim, moment, (window, &sight, rules))
            })
            .unwrap()
    };
    // Each hit is put to the resources first (`Player.OnDamaged`), then dealt.
    let deal = |decisions: crate::world::decisions::Decisions| {
        assert_eq!(decisions.harms.len(), 1);
        let harm = &decisions.harms[0];
        let (who, asked) = server.shared.world(|world| world.harm_asked(harm)).unwrap();
        assert_eq!(who, target);
        let now = server.shared.moment().now;
        let dealt = server.shared.world(|world| world.harm(harm, now));
        (asked, dealt)
    };
    // A bone the game does not have: the tag as sent, no part.
    let (asked, _) = deal(shoot(31086));
    assert_eq!(asked["bone"], 31086);
    assert_eq!(asked["part"], serde_json::Value::Null);
    // The head: named by the server.
    for _ in 0..2 {
        let (asked, dealt) = deal(shoot(SKEL_HEAD));
        assert_eq!(asked["part"], "head");
        assert!(dealt.resources.is_empty());
    }
    // The killing blow, to the left calf: the death carries it.
    let calf = romevi_natives::joaat("SKEL_L_Calf");
    let (asked, decisions) = deal(shoot(calf));
    assert_eq!(asked["health"], 0.0);
    let named: Vec<&str> = decisions
        .resources
        .iter()
        .map(|(_, event)| event.name.as_str())
        .collect();
    assert_eq!(named, [crate::world::fights::orders::PLAYER_DIED]);
    let died = &decisions.resources[0].1.args[0];
    assert_eq!(died["killer"], shooter.player_id.get());
    assert_eq!(died["bone"], calf);
    assert_eq!(died["part"], "leftLeg");
}

#[test]
fn a_seated_player_s_shots_and_aim_reach_the_others_unchanged() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let join = |name: &str| {
        let mut connection = Connection::join(address, name, "").unwrap();
        connection.report_loaded(0).unwrap();
        connection
    };
    let (mut watcher, mut shooter) = (join("alice"), join("bob"));
    let sync = |game: &mut Connection, sequence: u32, pose: Transform| {
        game.synchronize_waiting(0, sequence, Some(pose), &[], Duration::from_secs(5))
            .unwrap()
    };
    sync(&mut watcher, 1, pose(0.0));
    sync(&mut shooter, 1, pose(4.0));
    // The shooter sits in a car's passenger seat, aiming and shooting out of its window.
    let model = 0x0123_4567_89AB_CDEF;
    let car = server
        .shared
        .create_vehicle(
            "test",
            model,
            &romevi_session::entity::Body::at([4.0, 0.0, 0.0], 0.0),
        )
        .unwrap();
    let shooter_id = shooter.player_id;
    server
        .shared
        .lobby
        .lock()
        .unwrap()
        .entities
        .sit(shooter_id, car, 0, None, true, std::time::Instant::now())
        .unwrap();
    let flags = action::IN_VEHICLE | action::AIMING | action::SHOOTING;
    let combat = Combat {
        weapon: PISTOL,
        health: 200,
        max_health: 200,
        aim: Some([40.0, 12.0, 1.5]),
    };
    let seated = Transform::new([4.0, 0.0, 0.0], 0.0)
        .unwrap()
        .with_action(Action {
            flags,
            ..Action::default()
        })
        .unwrap()
        .with_ride(Some(Ride {
            model,
            seat: 0,
            position: [4.0, 0.0, 0.0],
            rotation: [0.0; 3],
            velocity: [0.0; 3],
        }))
        .unwrap()
        .with_combat(Some(combat))
        .unwrap();
    // The views carry the newest sample: a few syncs may pass first.
    let until = std::time::Instant::now() + Duration::from_secs(5);
    let (mut sequence, mut seen) = (1, None);
    while std::time::Instant::now() < until && seen.is_none() {
        sequence += 1;
        sync(&mut shooter, sequence, seated);
        seen = sync(&mut watcher, sequence, pose(0.0))
            .players
            .into_iter()
            .find(|(id, pose)| *id == shooter_id && pose.is_some_and(|pose| pose.ride().is_some()))
            .and_then(|(_, pose)| pose);
    }
    let seen = seen.expect("the watcher's view has the seated shooter");
    assert_eq!(seen.action().flags, flags);
    assert_eq!(seen.combat(), Some(combat));
    assert_eq!(seen.ride().map(|ride| ride.seat), Some(0));
}
