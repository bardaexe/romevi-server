// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The resource service's step against the world's lock: what scripts ask for is carried out
//! without the lock held, so a call that takes it itself never waits on its own thread.

use super::exchange::{PlayerList, Seen, apply, respawn, teleport};
use super::host::Host;
use super::tests::Fixture;
use crate::{Server, ServerOptions};

/// A server on loopback, not serving: the step runs on the test's thread.
fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// A script's profile call is carried out by the service's step, which reads the player's seat
/// under the world's lock. The step once ran the scripts' calls while it held that lock itself:
/// the resource thread waited on itself, and every thread that needed the world after it, which
/// froze the whole server. Here the second take fails the test at once instead (`Hub::world`).
#[test]
fn a_profile_call_is_carried_out_without_the_world_lock_held() {
    let fixture = Fixture::new();
    fixture.resource(
        "profiles",
        "scripts = ['server.lua']",
        "Command.Register('ask', function(_, args)
            Player.Get(tonumber(args[1])):GetProfile('username')
        end)",
    );
    let server = server();
    let hub = &server.shared;
    let (member, _) = hub
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    hub.request(&member, "LOADED 0 free-roam").unwrap();
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["profiles".into()],
        Some(std::sync::Arc::downgrade(hub)),
    )
    .unwrap();
    let mut list = PlayerList::default();
    hub.world(|lobby| Seen::read(hub, lobby, &mut list))
        .tell(&mut host);
    let id = member.id.get();
    host.console(&format!("ask {id}")).unwrap();
    apply(hub, &mut host);
    // An offline server answers every profile call at once, everything refused.
    let answered = hub.profiles.take_done();
    assert_eq!(answered.len(), 1, "the call reached the portal's queue");
    assert_eq!(answered[0].player, id);
}

/// How many spawns are ordered of player `id`'s game.
fn spawns(host: &Host, id: u64) -> usize {
    host.queues.get(&id).map_or(0, |orders| {
        orders
            .iter()
            .filter(|order| order.name() == romevi_session::order::SPAWN)
            .count()
    })
}

/// The default death system through the service's own turn: a dead player's game is ordered to
/// spawn, once, and the living are left alone.
#[test]
fn a_dead_player_is_spawned_once_by_a_turn() {
    let server = server();
    server.serve_in_background();
    let hub = &server.shared;
    let mut game =
        romevi_link::Connection::join(server.local_addr().unwrap(), "first", "").unwrap();
    game.report_loaded(0).unwrap();
    let pose = romevi_session::Transform::new([0.0, 0.0, 10.0], 0.0).unwrap();
    let wait = std::time::Duration::from_secs(5);
    game.synchronize_waiting(0, 1, Some(pose), &[], wait)
        .unwrap();
    hub.convars
        .write()
        .unwrap()
        .insert("death_respawn_ms".into(), "0".into());
    let fixture = Fixture::new();
    let mut host = fixture.host(&[]);
    let mut list = PlayerList::default();
    hub.world(|lobby| Seen::read(hub, lobby, &mut list))
        .tell(&mut host);
    let id = game.player_id;
    let before = spawns(&host, id.get());
    respawn(hub, &mut host);
    assert_eq!(spawns(&host, id.get()), before, "alive");
    hub.world(|world| world.set_player_health(id, 0.0, std::time::Instant::now()))
        .unwrap();
    for _ in 0..3 {
        respawn(hub, &mut host);
        assert_eq!(spawns(&host, id.get()), before + 1, "dead, once");
        apply(hub, &mut host);
    }
}

/// Which way player `id` faces in the pose the server keeps, in radians.
fn kept_heading(server: &Server, id: romevi_session::PlayerId) -> Option<f32> {
    server.shared.world(|lobby| {
        let motion = lobby.players.get(&id)?.motion.as_ref()?;
        Some(motion.transform?.heading())
    })
}

/// A resource's move keeps the heading it gave in the pose the server keeps, and one without a
/// heading leaves the way the player faced: it once turned them north.
#[test]
fn a_move_keeps_the_heading_it_gave_or_the_one_the_player_had() {
    /// The way the game said its player faced, in radians.
    const FACED: f32 = 1.25;
    /// The way a resource turns them, in radians.
    const TURNED: f32 = 2.5;
    /// How far a heading the game sends may be from the one it meant, in radians: more than one
    /// step of the wire's packed heading.
    const WIRE_STEP: f32 = 1e-3;
    let server = server();
    server.serve_in_background();
    let mut game =
        romevi_link::Connection::join(server.local_addr().unwrap(), "first", "").unwrap();
    game.report_loaded(0).unwrap();
    let pose = romevi_session::Transform::new([0.0, 0.0, 10.0], FACED).unwrap();
    let wait = std::time::Duration::from_secs(5);
    game.synchronize_waiting(0, 1, Some(pose), &[], wait)
        .unwrap();
    let id = game.player_id;
    // The wire carries a heading in steps: the one kept is within a step of what the game said.
    let faced = kept_heading(&server, id).expect("a pose");
    assert!((faced - FACED).abs() < WIRE_STEP, "{faced}");
    let mut decisions = crate::world::decisions::Decisions::default();
    server.shared.world(|lobby| {
        teleport(lobby, id.get(), ([5.0, 5.0, 10.0], None), &mut decisions);
    });
    assert_eq!(kept_heading(&server, id), Some(faced));
    server.shared.world(|lobby| {
        teleport(
            lobby,
            id.get(),
            ([9.0, 9.0, 10.0], Some(TURNED)),
            &mut decisions,
        );
    });
    assert_eq!(kept_heading(&server, id), Some(TURNED));
}
