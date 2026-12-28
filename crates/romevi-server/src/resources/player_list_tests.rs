// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players the script thread tells its host: read once a turn, and made again only when the
//! world or the permissions changed what they show. Every list not made again is checked
//! against a fresh one inside `PlayerList::changed` itself.

use super::exchange::{Listed, PlayerList, Seen, script_players};
use super::host::Host;
use super::service::Request;
use super::tests::{Fixture, seen};
use super::{hooks, thread};
use crate::app::hub::world_locks;
use crate::{Server, ServerOptions};
use romevi_link::Connection;
use romevi_script::ScriptPlayer;
use romevi_session::{Action, Combat, Error, PlayerId, Transform};
use std::{sync::mpsc, time::Duration};

/// How long a game waits for the server's answer.
const WAIT: Duration = Duration::from_secs(5);

/// The turns run with nothing changed between them.
const IDLE_TURNS: usize = 100;

/// The requests of one turn in the lock count.
const REQUESTS: usize = 8;

/// The health a resource sets in the test, in game units.
const SET_HEALTH: f32 = 60.0;

/// The most health the test's games report, in game units.
const MAX_HEALTH: u16 = 200;

/// The health the test's games report, in game units.
const REPORTED_HEALTH: u16 = 150;

/// A routing bucket other than the default one.
const OTHER_BUCKET: u32 = 3;

fn server() -> Server {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    server
}

/// A pose at `x` on the first axis, at full health.
fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0)
        .unwrap()
        .with_action(Action::default())
        .unwrap()
        .with_combat(Some(Combat {
            weapon: 0,
            health: MAX_HEALTH,
            max_health: MAX_HEALTH,
            aim: None,
        }))
        .unwrap()
}

/// A pose at the origin with `health` of [`MAX_HEALTH`].
fn pose_with_health(health: u16) -> Transform {
    pose(0.0)
        .with_combat(Some(Combat {
            weapon: 0,
            health,
            max_health: MAX_HEALTH,
            aim: None,
        }))
        .unwrap()
}

/// A game joined and in free roam, its first pose (at `x`) taken.
fn joined(server: &Server, name: &str, x: f32) -> Connection {
    let mut game = Connection::join(server.local_addr().unwrap(), name, "").unwrap();
    game.report_loaded(0).unwrap();
    game.synchronize_waiting(0, 1, Some(pose(x)), &[], WAIT)
        .unwrap();
    game
}

/// One turn's reading of the players: the list, when it was made again.
fn turn(server: &Server, list: &mut PlayerList) -> Option<Vec<ScriptPlayer>> {
    let hub = &server.shared;
    hub.world(|lobby| list.changed(hub, lobby))
        .map(Listed::together)
}

/// The list made from the world now.
fn fresh(server: &Server) -> Vec<ScriptPlayer> {
    let hub = &server.shared;
    hub.world(|lobby| {
        let permissions = hub.permissions.read().unwrap();
        script_players(hub, lobby, &permissions)
    })
}

/// After `change`: the next turn makes the list exactly once, as a fresh one is, and the turn
/// after it not again. The list.
fn made_once(server: &Server, list: &mut PlayerList, change: &str) -> Vec<ScriptPlayer> {
    let before = list.made;
    let players = turn(server, list).unwrap_or_else(|| panic!("{change}: not made again"));
    assert_eq!(list.made - before, 1, "{change}: made once");
    assert_eq!(players, fresh(server), "{change}: as a fresh list");
    assert!(turn(server, list).is_none(), "{change}: made again");
    assert_eq!(list.made - before, 1, "{change}: made once");
    players
}

/// Player `id` in `players`.
fn listed(players: &[ScriptPlayer], id: PlayerId) -> &ScriptPlayer {
    players
        .iter()
        .find(|player| player.id == id.get())
        .expect("listed")
}

#[test]
fn idle_turns_make_the_players_once() {
    let server = server();
    let _first = joined(&server, "first", 0.0);
    let _second = joined(&server, "second", 2.0);
    let mut list = PlayerList::default();
    let players = turn(&server, &mut list).expect("the first turn makes the list");
    assert_eq!(players.len(), 2);
    for _ in 0..IDLE_TURNS {
        assert!(turn(&server, &mut list).is_none());
    }
    assert_eq!(list.made, 1, "one list over {IDLE_TURNS} idle turns");
}

#[test]
fn each_change_the_list_shows_makes_it_once_and_a_bucket_does_not() {
    let server = server();
    let hub = &server.shared;
    let mut first = joined(&server, "first", 0.0);
    let id = first.player_id;
    let mut list = PlayerList::default();
    made_once(&server, &mut list, "the first turn");
    // A join.
    let second = joined(&server, "second", 2.0);
    let players = made_once(&server, &mut list, "a join");
    let looked_up = list.looked_up;
    assert_eq!(listed(&players, second.player_id).name, "second");
    // A pose.
    first
        .synchronize_waiting(0, 2, Some(pose(7.0)), &[], WAIT)
        .unwrap();
    let players = made_once(&server, &mut list, "a pose");
    assert_eq!(listed(&players, id).coords, Some([7.0, 0.0, 0.0]));
    // Health a resource sets.
    hub.set_player_health(id, SET_HEALTH).unwrap();
    let players = made_once(&server, &mut list, "health");
    assert_eq!(listed(&players, id).health, Some(SET_HEALTH));
    // Who moved or was hurt is still who they were: names and rights are not looked up again.
    assert_eq!(list.looked_up, looked_up);
    // A permission, as the console's `add_principal` changes it.
    assert!(!listed(&players, id).admin);
    let line = format!("add_principal player.{} group.admin", id.get());
    let change = romevi_script::ace::Change::parse(&line).unwrap().unwrap();
    hub.permissions.write().unwrap().apply(&change).unwrap();
    let players = made_once(&server, &mut list, "a permission");
    assert!(listed(&players, id).admin);
    assert_eq!(list.looked_up, looked_up + 1);
    // A routing bucket is not on the list: the list is not made again, and it is still
    // what a fresh one is (checked inside `changed`).
    assert!(hub.set_player_bucket(id, OTHER_BUCKET));
    assert_eq!(hub.player_bucket(id), Some(OTHER_BUCKET));
    let before = list.made;
    assert!(turn(&server, &mut list).is_none(), "a bucket");
    assert_eq!(list.made, before, "a bucket");
    // The seat taken back on a new connection: the old pose no longer counts.
    first.resume().unwrap();
    let players = made_once(&server, &mut list, "a seat taken back");
    assert_eq!(listed(&players, id).coords, None);
    // A leave: the seat freed (as a kick, the end of the grace time or a closed launcher do).
    hub.world(|world| world.remove(second.player_id));
    let players = made_once(&server, &mut list, "a leave");
    assert!(
        players
            .iter()
            .all(|player| player.id != second.player_id.get())
    );
    assert_eq!(players.len(), 1);
}

/// The players and the seats are read once for a turn's requests, under one lock of the world,
/// not before each of them; a request is still answered only on the connection that holds its
/// seat.
#[test]
fn a_turn_of_requests_reads_the_players_and_seats_under_one_lock() {
    let server = server();
    let hub = &server.shared;
    let game = joined(&server, "first", 0.0);
    let connection = hub.world(|world| world.seats[&game.player_id].connection);
    let fixture = Fixture::new();
    let mut host = fixture.host(&[]);
    let mut entity_hooks = hooks::EntityHooks::default();
    let mut list = PlayerList::default();
    let mut answers = Vec::new();
    let mut batch = |connection: u64| {
        (0..REQUESTS)
            .map(|_| {
                let (reply, answer) = mpsc::sync_channel(1);
                answers.push((connection, answer));
                Request::Frame(game.player_id.get(), connection, "RESOURCES".into(), reply)
            })
            .collect::<Vec<_>>()
    };
    let requests = batch(connection);
    let before = world_locks();
    thread::serve(
        hub,
        &mut host,
        (&mut entity_hooks, &mut list),
        (None, requests),
    );
    // Before O-S5 each request also read its seat and the seats' connections: 1 + 2 * 8.
    assert_eq!(
        world_locks() - before,
        1,
        "one lock for {REQUESTS} requests"
    );
    assert_eq!(
        list.made, 1,
        "the players made once for {REQUESTS} requests"
    );
    // Another connection than the seat's: refused, at the same one lock.
    let requests = batch(connection + 1);
    let before = world_locks();
    thread::serve(
        hub,
        &mut host,
        (&mut entity_hooks, &mut list),
        (None, requests),
    );
    assert_eq!(
        world_locks() - before,
        1,
        "one lock for {REQUESTS} requests"
    );
    assert_eq!(list.made, 1, "and not made again with nothing changed");
    for (asked_on, answer) in answers {
        let answer: Result<String, Error> = answer.try_recv().unwrap();
        if asked_on == connection {
            assert!(answer.unwrap().starts_with("RESOURCES"));
        } else {
            assert!(matches!(answer, Err(Error::Key)));
        }
    }
}

/// What a resource changes in one request is seen by the next request of the same turn: the
/// players are read again before it, under one more lock, and only when something changed.
#[test]
fn a_change_one_request_makes_is_seen_by_the_next_at_one_more_lock() {
    let fixture = Fixture::new();
    fixture.resource(
        "mode",
        "scripts = ['server.lua']",
        "Command.Register('heal', function(_, args)
            Player.Get(tonumber(args[1])):SetHealth(60)
        end)
        Command.Register('health', function(_, args)
            seen(Player.Get(tonumber(args[1])):GetHealth())
        end)",
    );
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let hub = &server.shared;
    let (member, _) = hub
        .join(&format!("JOIN {} guest p1 -", romevi_session::VERSION))
        .unwrap();
    let id = member.id.get();
    hub.request(&member, "LOADED 0 free-roam").unwrap();
    let sync = romevi_session::state::Sync {
        epoch: 0,
        sequence: 1,
        ack: 0,
        base: 0,
        sample: Some(romevi_session::state::Packed::pack(pose_with_health(
            REPORTED_HEALTH,
        ))),
        reports: Vec::new(),
    }
    .encode(None);
    let requester = crate::app::Requester {
        id: member.id,
        connection: member.connection,
    };
    hub.sync(&requester, &sync).unwrap();
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["mode".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    let mut entity_hooks = hooks::EntityHooks::default();
    let mut list = PlayerList::default();
    let console = |line: &str| Request::Console(format!("{line} {id}"));
    // What the turn read at its top, as the thread does.
    let read = |host: &mut Host, list: &mut PlayerList| {
        let mut turn = hub.world(|lobby| Seen::read(hub, lobby, list));
        turn.tell(host);
        turn
    };
    let healths = |host: &mut Host| -> Vec<Option<f64>> {
        seen(host).iter().map(|values| values[0].as_f64()).collect()
    };
    crate::resources::api::player::spawned(&host.book, id);
    // Nothing changed since the turn's read: its requests take no lock.
    let turn = read(&mut host, &mut list);
    let before = world_locks();
    let batch = vec![console("health"), console("health")];
    thread::serve(
        hub,
        &mut host,
        (&mut entity_hooks, &mut list),
        (Some(turn), batch),
    );
    assert_eq!(world_locks() - before, 0, "nothing changed");
    let reported = Some(f64::from(REPORTED_HEALTH));
    assert_eq!(healths(&mut host), [reported, reported]);
    // The first request sets the health (one lock, its own): the second sees it, after one
    // more lock to read the players again.
    let turn = read(&mut host, &mut list);
    let made = list.made;
    let before = world_locks();
    let batch = vec![console("heal"), console("health")];
    thread::serve(
        hub,
        &mut host,
        (&mut entity_hooks, &mut list),
        (Some(turn), batch),
    );
    assert_eq!(
        world_locks() - before,
        2,
        "the health set, then the players read again"
    );
    assert_eq!(list.made - made, 1, "made again once");
    assert_eq!(healths(&mut host), [Some(f64::from(SET_HEALTH))]);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}
