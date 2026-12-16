// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_session::parse_snapshot;

fn bind(capacity: usize) -> Server { todo!("B-b §11.1 bind") }

fn join<'a>(shared: &'a Shared, frame: &str) -> Result<Member<'a>, Error> { todo!("B-b §11.2 join") }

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

fn sync(epoch: u64, sequence: u32, x: f32) -> Vec<u8> { todo!("B-b §11.3 sync") }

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
