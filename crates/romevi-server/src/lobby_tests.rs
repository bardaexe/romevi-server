// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_session::parse_snapshot;

fn bind(capacity: usize) -> Server {
    Server::bind(ServerOptions {
        listen: ([127, 0, 0, 1], 0).into(),
        capacity,
        key: String::new(),
    })
    .expect("local test server")
}

/// Join and drop the token; most tests only need the member.
fn join<'a>(shared: &'a Shared, frame: &str) -> Result<Member<'a>, Error> {
    shared.join(frame).map(|(member, _)| member)
}

/// A full sync: a pose at `x`, with `combat` when given.
fn sync_with(epoch: u64, sequence: u32, x: f32, combat: Option<(u16, u16)>) -> Vec<u8> {
    let (health, flags) = combat.unwrap_or((0, 0));
    let mut pose = romevi_session::Transform::new([x, 0.0, 0.0], 0.0)
        .expect("pose")
        .with_action(romevi_session::Action {
            flags,
            ..romevi_session::Action::default()
        })
        .expect("action");
    if combat.is_some() {
        pose = pose
            .with_combat(Some(romevi_session::Combat {
                weapon: 0,
                health,
                max_health: 200,
                aim: None,
            }))
            .expect("combat");
    }
    romevi_session::state::Sync {
        epoch,
        sequence,
        ack: 0,
        base: 0,
        sample: Some(romevi_session::state::Packed::pack(pose)),
        reports: Vec::new(),
    }
    .encode(None)
}

fn sync(epoch: u64, sequence: u32, x: f32) -> Vec<u8> {
    sync_with(epoch, sequence, x, None)
}

/// Send a sync as `member`; the view it is answered with.
fn send(shared: &Shared, member: &Member<'_>, bytes: &[u8]) -> romevi_session::state::View {
    let answer = shared
        .sync(
            &Requester {
                id: member.id,
                connection: member.connection,
            },
            bytes,
        )
        .expect("sync");
    // Every view in these tests is read without a baseline: the syncs never confirm one.
    romevi_session::state::View::decode(&answer, |_| None).expect("view")
}

/// Where the server keeps each player, in join order.
fn positions(shared: &Shared) -> Vec<f32> {
    shared
        .lobby
        .lock()
        .unwrap()
        .players
        .values()
        .map(|player| {
            player
                .motion
                .and_then(|m| m.transform)
                .map_or(f32::NAN, |pose| pose.position()[0])
        })
        .collect()
}

#[test]
fn other_protocol_versions_roles_and_story_frames_are_refused() {
    let server = bind(4);
    let lobby = &server.shared;
    let member = join(lobby, &format!("JOIN {VERSION} guest member -")).expect("member");

    for frame in [
        "JOIN 4 guest guest -",
        "JOIN 5 guest guest -",
        "JOIN 6 guest guest -",
        "JOIN 7 guest guest -",
        "JOIN 8 guest guest -",
        "JOIN 10 guest guest -",
        "JOIN 11 guest guest -",
        "JOIN 12 guest guest -",
        "JOIN 13 guest guest -",
        "JOIN 14 guest guest -",
        "JOIN 15 guest guest -",
        "JOIN 16 guest guest -",
        "JOIN 17 guest guest -",
        "JOIN 19 guest guest -",
        "JOIN 3 guest guest -",
    ] {
        assert!(matches!(join(lobby, frame), Err(Error::Version)), "{frame}");
    }
    assert!(matches!(
        lobby.resume("RESUME 4 0123456789abcdef0123456789abcdef"),
        Err(Error::Version)
    ));
    // No player hosts: there is one role, and Story frames are unknown.
    assert!(matches!(
        join(lobby, &format!("JOIN {VERSION} host host -")),
        Err(Error::BadFrame)
    ));
    for frame in ["STORY duo 32 4", "OBSERVE 1 jason", "PROGRESS 1 1"] {
        assert!(
            matches!(lobby.request(&member, frame), Err(Error::BadFrame)),
            "{frame}"
        );
    }
    let state = lobby.state(None).expect("state");
    assert!(state.starts_with("STATE free-roam "), "{state}");
    assert_eq!(parse_snapshot(&state).expect("wire").capacity, 4);
}

#[test]
fn the_server_fills_to_its_capacity() {
    let server = bind(2);
    let lobby = &server.shared;
    let _a = join(lobby, &format!("JOIN {VERSION} guest a -")).expect("a");
    let _b = join(lobby, &format!("JOIN {VERSION} guest b -")).expect("b");
    assert!(matches!(
        join(lobby, &format!("JOIN {VERSION} guest c -")),
        Err(Error::Full)
    ));
}

#[test]
fn the_upkeep_frames_of_the_old_protocol_are_gone() {
    // A connection says it is there itself, and motion goes as datagrams: KEEPALIVE, DATAGRAM
    // and SYNC are not requests any more, and change nothing.
    let server = bind(2);
    let lobby = &server.shared;
    let member = join(lobby, &format!("JOIN {VERSION} guest a -")).expect("a");
    let before = lobby.state(None).expect("before");
    for frame in ["KEEPALIVE", "DATAGRAM", "SYNC 10"] {
        assert!(
            matches!(lobby.request(&member, frame), Err(Error::BadFrame)),
            "{frame}"
        );
    }
    assert_eq!(lobby.state(None).expect("after"), before);
}

#[test]
fn a_seat_survives_a_dropped_connection_for_the_grace_time() {
    // Given: two members.
    let server = bind(4);
    let lobby = &server.shared;
    let snapshot =
        || parse_snapshot(&lobby.state(None).expect("server snapshot")).expect("wire format");
    let (first, token) = lobby
        .join(&format!("JOIN {VERSION} guest first -"))
        .expect("first");
    let (other, _) = lobby
        .join(&format!("JOIN {VERSION} guest other -"))
        .expect("other");
    let before = snapshot();

    // When: the first connection drops and it resumes with its token.
    let id = first.id;
    drop(first);
    assert!(snapshot().players.iter().any(|player| player.id == id));
    assert!(matches!(
        lobby.resume(&format!(
            "RESUME {VERSION} 0123456789abcdef0123456789abcdef"
        )),
        Err(Error::Key)
    ));
    assert!(matches!(
        lobby.resume(&format!("RESUME {VERSION} not-a-token")),
        Err(Error::BadFrame)
    ));
    assert!(matches!(
        lobby.resume(&format!("RESUME 4 {token}")),
        Err(Error::Version)
    ));
    let (first, renewed) = lobby
        .resume(&format!("RESUME {VERSION} {token}"))
        .expect("resume");

    // Then: same seat and world, a new token; the old one is spent.
    assert_eq!(first.id, id);
    assert_ne!(renewed, token);
    assert_eq!(snapshot().world_epoch, before.world_epoch);
    assert!(matches!(
        lobby.resume(&format!("RESUME {VERSION} {token}")),
        Err(Error::Key)
    ));

    // And: a resume while the old connection is still open takes the seat over.
    let (newest, _) = lobby
        .resume(&format!("RESUME {VERSION} {renewed}"))
        .expect("take over");
    assert!(!lobby.holds_seat(&first));
    assert!(lobby.holds_seat(&newest));
    drop(first);
    assert!(snapshot().players.iter().any(|player| player.id == id));

    // And: after the grace time the seat is freed.
    drop(newest);
    lobby
        .lobby
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .rewind_departures(GRACE);
    lobby
        .request(&other, "POLL")
        .expect("any request expires old seats");
    assert!(snapshot().players.iter().all(|player| player.id != id));

    // And: the other seat is kept the same way, then freed.
    let other_id = other.id;
    drop(other);
    assert!(
        snapshot()
            .players
            .iter()
            .any(|player| player.id == other_id)
    );
    let mut state = lobby.lobby.lock().unwrap_or_else(|e| e.into_inner());
    state.rewind_departures(GRACE);
    state.expire(Instant::now());
    drop(state);
    assert!(
        snapshot()
            .players
            .iter()
            .all(|player| player.id != other_id)
    );
}

#[test]
fn a_dropped_seat_is_kept_for_the_whole_reconnect_window() {
    // The game keeps trying for `RECONNECT_WINDOW`; the seat is kept as long, no longer.
    assert_eq!(GRACE, romevi_session::RECONNECT_WINDOW);
    let server = bind(2);
    let lobby = &server.shared;
    let (member, token) = lobby
        .join(&format!("JOIN {VERSION} guest first -"))
        .expect("first");
    let id = member.id;
    drop(member);
    // A second before the window ends: still there, and taken back with the token.
    lobby
        .lobby
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .rewind_departures(romevi_session::RECONNECT_WINDOW - Duration::from_secs(1));
    let (member, token) = lobby
        .resume(&format!("RESUME {VERSION} {token}"))
        .expect("resumed within the window");
    assert_eq!(member.id, id);
    // Dropped again and the whole window gone by: the seat is freed and the token is spent.
    drop(member);
    lobby
        .lobby
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .rewind_departures(romevi_session::RECONNECT_WINDOW);
    assert!(matches!(
        lobby.resume(&format!("RESUME {VERSION} {token}")),
        Err(Error::Key)
    ));
}

#[test]
fn members_get_checked_motion_and_only_nearby_players() {
    // Given: three loaded players.
    let server = bind(4);
    let lobby = &server.shared;
    let near = join(lobby, &format!("JOIN {VERSION} guest near -")).expect("near");
    let far = join(lobby, &format!("JOIN {VERSION} guest far -")).expect("far");
    let other = join(lobby, &format!("JOIN {VERSION} guest other -")).expect("other");
    let epoch = parse_snapshot(&lobby.state(None).expect("state"))
        .expect("wire")
        .world_epoch;
    for member in [&near, &far, &other] {
        lobby
            .request(member, &format!("LOADED {epoch} free-roam"))
            .expect("loaded");
    }
    send(lobby, &near, &sync(epoch, 1, 0.0));
    send(lobby, &far, &sync(epoch, 1, 500.0));
    send(lobby, &other, &sync(epoch, 1, 50.0));

    // When: each sends its state again and reads its view.
    let names = |ids: Vec<PlayerId>| {
        let lobby = lobby.lobby.lock().unwrap();
        ids.iter()
            .map(|id| lobby.players[id].name.clone())
            .collect::<Vec<_>>()
    };
    let seen = |member: &Member<'_>, x: f32| {
        names(
            send(lobby, member, &sync(epoch, 2, x))
                .players
                .iter()
                .filter(|(_, pose)| pose.is_some())
                .map(|(id, _)| *id)
                .collect(),
        )
    };

    // Then: members see the players within range, nearest first, and never themselves.
    assert_eq!(seen(&near, 0.0), ["other"]);
    assert!(seen(&far, 500.0).is_empty());
    assert_eq!(seen(&other, 50.0), ["near"]);

    // And: an impossible jump is not stored.
    send(lobby, &near, &sync(epoch, 3, 5000.0));
    assert_eq!(positions(lobby), [0.0, 500.0, 50.0]);

    // And: a member that has not loaded the current world sees nobody.
    let late = join(lobby, &format!("JOIN {VERSION} guest late -")).expect("late");
    assert!(send(lobby, &late, &sync(epoch, 1, 0.0)).players.is_empty());
    // And: STATE is the roster, without anyone's state.
    let roster = parse_snapshot(&lobby.state(None).expect("state")).expect("wire");
    assert_eq!(roster.players.len(), 4);
    assert!(roster.players.iter().all(|player| player.motion.is_none()));
}

#[test]
fn the_server_keeps_health_and_shows_its_own() {
    // Given: a and b stand together, unhurt.
    let server = bind(4);
    let lobby = &server.shared;
    let a = join(lobby, &format!("JOIN {VERSION} guest a -")).expect("a");
    let b = join(lobby, &format!("JOIN {VERSION} guest b -")).expect("b");
    let epoch = parse_snapshot(&lobby.state(None).expect("state"))
        .expect("wire")
        .world_epoch;
    for member in [&a, &b] {
        lobby
            .request(member, &format!("LOADED {epoch} free-roam"))
            .expect("loaded");
    }
    send(lobby, &a, &sync_with(epoch, 1, 0.0, Some((200, 0))));
    send(lobby, &b, &sync_with(epoch, 1, 10.0, Some((200, 0))));
    let health_of_a = |sequence: u32| {
        send(lobby, &b, &sync_with(epoch, sequence, 10.0, Some((200, 0))))
            .players
            .iter()
            .find(|(id, _)| *id == a.id)
            .and_then(|(_, sample)| sample.as_ref()?.combat)
            .expect("combat")
            .health
    };

    // When: a's own world hurts it, and its game then claims full health at once.
    send(lobby, &a, &sync_with(epoch, 2, 0.0, Some((120, 0))));
    send(lobby, &a, &sync_with(epoch, 3, 0.0, Some((200, 0))));
    // Then: b is shown a's health as the server keeps it, risen only as fast as it may.
    assert!(health_of_a(2) < 200);
}

#[test]
fn a_respawn_shows_the_model_the_player_s_last_sample_had() {
    let server = bind(4);
    let lobby = &server.shared;
    let a = join(lobby, &format!("JOIN {VERSION} guest a -")).expect("a");
    let b = join(lobby, &format!("JOIN {VERSION} guest b -")).expect("b");
    let epoch = parse_snapshot(&lobby.state(None).expect("state"))
        .expect("wire")
        .world_epoch;
    for member in [&a, &b] {
        lobby
            .request(member, &format!("LOADED {epoch} free-roam"))
            .expect("loaded");
    }
    let model = 0x1234_5678_9ABC_DEF0;
    let pose = romevi_session::Transform::new([0.0; 3], 0.0)
        .expect("pose")
        .with_model(model);
    let sample = romevi_session::state::Sync {
        epoch,
        sequence: 1,
        ack: 0,
        base: 0,
        sample: Some(romevi_session::state::Packed::pack(pose)),
        reports: Vec::new(),
    }
    .encode(None);
    send(lobby, &a, &sample);
    send(lobby, &b, &sync(epoch, 1, 10.0));
    let spawn = romevi_session::Transform::new([5.0, 0.0, 0.0], 0.0).expect("spawn");
    let seen_a = |sequence: u32| {
        let view = send(lobby, &b, &sync(epoch, sequence, 10.0));
        let (_, sample) = *view
            .players
            .iter()
            .find(|(id, _)| *id == a.id)
            .expect("a listed");
        sample.expect("a has a pose").unpack().expect("pose")
    };

    // A resource respawns a: it is despawned, then its game confirms the new spawn.
    {
        let mut state = lobby.lobby.lock().unwrap();
        state.despawned(a.id);
        state.spawned_at(a.id, spawn);
    }
    // b sees a at the spawn, as the model a's game last sent.
    let shown = seen_a(2);
    assert_eq!(shown.position(), [5.0, 0.0, 0.0]);
    assert_eq!(shown.model(), model);

    // A player whose game never named a model is spawned with none.
    let c = join(lobby, &format!("JOIN {VERSION} guest c -")).expect("c");
    let mut state = lobby.lobby.lock().unwrap();
    state.spawned_at(c.id, spawn);
    assert_eq!(state.pose(c.id).map(|pose| pose.model()), Some(0));
}

#[test]
fn a_sign_in_ticket_puts_the_profile_name_on_the_player() {
    let server = bind(4);
    // Without player profiles a ticket proves nothing and is not checked.
    assert!(
        join(
            &server.shared,
            &format!("JOIN {VERSION} guest early - t1.1.1.00")
        )
        .is_ok()
    );
    server.set_accounts(
        auth::Auth::new(accounts::Store::in_memory(), auth::portal::testing::keys())
            .expect("accounts"),
    );
    let store = server.shared.accounts.get().expect("accounts on").store();
    let profile = store
        .sign_in("account-77", "Autumn Leaf", 0)
        .expect("profile");
    let key = store.ticket_key().expect("key");
    let good = key.issue(profile.id, u64::MAX / 2);

    let member = join(
        &server.shared,
        &format!("JOIN {VERSION} guest anything - {good}"),
    )
    .expect("signed in");
    let lobby = server.shared.lobby.lock().unwrap();
    assert_eq!(lobby.players[&member.id].name, "Autumn_Leaf");
    assert_eq!(lobby.seats[&member.id].profile, Some(profile.id));
    drop(lobby);

    let expired = key.issue(profile.id, 1);
    for bad in [expired.as_str(), "t1.4d.ffffffff.00", "nonsense"] {
        assert!(
            matches!(
                server
                    .shared
                    .join(&format!("JOIN {VERSION} guest g - {bad}")),
                Err(Error::Ticket)
            ),
            "{bad}"
        );
    }
    // A plain join still works next to profiles.
    assert!(join(&server.shared, &format!("JOIN {VERSION} guest plain -")).is_ok());
}

#[test]
fn the_owner_and_listed_accounts_are_admins_and_no_one_else() {
    let server = bind(4);
    server.set_accounts(
        auth::Auth::new(accounts::Store::in_memory(), auth::portal::testing::keys())
            .expect("accounts"),
    );
    let store = server.shared.accounts.get().expect("accounts on").store();
    let key = store.ticket_key().expect("key");
    let join_as = |account: &str| {
        let profile = store.sign_in(account, account, 0).expect("profile");
        join(
            &server.shared,
            &format!(
                "JOIN {VERSION} guest x - {}",
                key.issue(profile.id, u64::MAX / 2)
            ),
        )
        .expect("signed in")
        .id
    };
    let (owner, listed, other) = (join_as("owner-1"), join_as("friend-2"), join_as("player-3"));
    let plain = join(&server.shared, &format!("JOIN {VERSION} guest plain -"))
        .expect("plain")
        .id;
    let admins = |server: &Server| {
        let lobby = server.shared.lobby.lock().unwrap();
        [owner, listed, other, plain].map(|id| server.shared.is_admin(id, &lobby.seats[&id]))
    };
    assert_eq!(admins(&server), [false; 4]);
    server.set_owner(Some("owner-1".into()));
    let mut permissions = romevi_script::ace::Permissions::default();
    permissions
        .apply(
            &romevi_script::ace::Change::parse(
                "add_principal identifier.account:friend-2 group.admin",
            )
            .unwrap()
            .unwrap(),
        )
        .unwrap();
    server.set_permissions(permissions);
    assert_eq!(admins(&server), [true, true, false, false]);
    // A portal that does not name the owner leaves only the listed admins.
    server.set_owner(None);
    assert_eq!(admins(&server), [false, true, false, false]);
    // A player's own id is a principal too (`player.<id>`).
    let mut permissions = romevi_script::ace::Permissions::default();
    permissions
        .apply(
            &romevi_script::ace::Change::parse(&format!(
                "add_principal player.{} group.admin",
                other.get()
            ))
            .unwrap()
            .unwrap(),
        )
        .unwrap();
    server.set_permissions(permissions);
    assert_eq!(admins(&server), [false, false, true, false]);
}

#[test]
fn only_games_in_free_roam_enter_the_world_and_stuck_ones_are_removed() {
    let server = bind(4);
    let shared = &server.shared;
    let roaming = join(shared, &format!("JOIN {VERSION} guest roaming -")).unwrap();
    let story = join(shared, &format!("JOIN {VERSION} guest story -")).unwrap();

    // A game that did not end its story is not let into the world.
    assert!(matches!(
        shared.request(&story, "LOADED 0"),
        Err(Error::Story)
    ));
    assert!(matches!(
        shared.request(&story, "LOADED 0 story"),
        Err(Error::Story)
    ));
    assert!(matches!(
        shared.request(&roaming, "LOADED 0 free-roam extra"),
        Err(Error::BadFrame)
    ));
    shared.request(&roaming, "LOADED 0 free-roam").unwrap();

    // Past the deadline, the one still in its story gives its slot back and is told why.
    let mut lobby = shared.lobby.lock().unwrap();
    for seat in lobby.seats.values_mut() {
        seat.waiting -= FREE_ROAM_WITHIN + Duration::from_secs(1);
    }
    shared.expire_lobby(&mut lobby);
    assert!(lobby.seats.contains_key(&roaming.id));
    assert!(!lobby.seats.contains_key(&story.id));
    drop(lobby);
    assert!(matches!(
        shared.removals.take(story.connection),
        Some(Error::Story)
    ));
    assert!(shared.removals.take(roaming.connection).is_none());
}

/// What `listener` is pushed for `wait`, by event name (pings and packets are passed over).
fn heard(
    listener: &romevi_session::Listener,
    wait: Duration,
) -> Vec<romevi_session::resource::Event> {
    let until = Instant::now() + wait;
    let mut heard = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        match listener.wait(left) {
            Some(romevi_session::Pushed::Events(events)) => heard.extend(events),
            Some(romevi_session::Pushed::Packets(_)) => {}
            Some(romevi_session::Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
            None => break,
        }
    }
    heard
}

/// The first event named `name` within 5 s.
fn heard_one(listener: &romevi_session::Listener, name: &str) -> romevi_session::resource::Event {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let left = until
            .checked_duration_since(Instant::now())
            .unwrap_or_else(|| panic!("no {name} arrived"));
        match listener.wait(left) {
            Some(romevi_session::Pushed::Events(events)) => {
                if let Some(event) = events.into_iter().find(|event| event.name == name) {
                    return event;
                }
            }
            Some(romevi_session::Pushed::Packets(_)) => {}
            Some(romevi_session::Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
            None => panic!("no {name} arrived"),
        }
    }
}

/// A game that is still in its story when the game mode spawns it (a database call first, as
/// game modes do on join) gets the spawn once it reports free roam, carries it out, and the
/// server confirms it: before, the order came at join, the game carried it out during its story,
/// and the server refused the answer of a game not yet in free roam, saying nothing.
#[test]
fn a_spawn_ordered_at_join_reaches_a_game_that_reaches_free_roam_later() {
    let root = std::env::temp_dir().join(format!("romevi-join-spawn-{}", std::process::id()));
    let mode = root.join("mode");
    std::fs::create_dir_all(&mode).unwrap();
    std::fs::write(mode.join("manifest.lua"), "script 'server.lua'").unwrap();
    std::fs::write(
        mode.join("server.lua"),
        "
        Player.OnJoining(function(player)
            local rows = Database.Query('SELECT ? AS id', { player:GetIdentifiers()[1] })
            assert(rows[1].id, 'the player is known when they join')
            player:Spawn(Vector3(12.0, 34.0, 56.0), 0.0)
        end)
        -- What the game mode does once they are in reaches their game: armour, here.
        Player.OnSpawned(function(player)
            player:SetArmour(100)
        end)
        ",
    )
    .unwrap();
    let server = bind(4);
    server.set_world(&root.join("world.sqlite"), None).unwrap();
    server.set_accounts(
        auth::Auth::new(accounts::Store::in_memory(), auth::portal::testing::keys())
            .expect("accounts"),
    );
    let store = server.shared.accounts.get().expect("accounts on").store();
    let profile = store.sign_in("account-9", "Root", 0).expect("profile");
    let ticket = store
        .ticket_key()
        .expect("key")
        .issue(profile.id, u64::MAX / 2);
    server
        .set_resource_list(
            root.clone(),
            root.join("framework.sqlite"),
            vec!["mode".into()],
        )
        .unwrap();
    let address = server.local_addr().unwrap();
    // The server thread ends with the test process.
    std::thread::spawn(move || server.run());

    let mut game =
        romevi_session::Connection::join_as(address, "root", "", Some(&ticket)).expect("joined");
    let listener = game.listen().expect("push stream");
    // Loading: its story still runs, and no spawn comes.
    let early = heard(&listener, Duration::from_millis(1500));
    assert!(
        !early.iter().any(|event| event.name == "romevi:spawn"),
        "{early:?}"
    );
    // Free roam: the spawn the game mode ordered at join arrives.
    game.report_loaded(0).expect("free roam");
    let spawn = heard_one(&listener, "romevi:spawn");
    assert_eq!(
        (spawn.args[0]["x"].as_f64(), spawn.args[0]["y"].as_f64()),
        (Some(12.0), Some(34.0))
    );
    // Carried out and answered: the server takes it, and the game mode hears of it.
    game.send_event(
        &romevi_session::resource::Event::new("romevi:spawned", vec![spawn.args[1].clone()])
            .unwrap(),
    )
    .expect("answered");
    heard_one(&listener, "romevi:armour");
    drop(listener);
    let _ = std::fs::remove_dir_all(&root);
}
