// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_session::parse_snapshot;

/// An open server on this PC (no accounts, no key) with `capacity` slots.
fn bind(capacity: usize) -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity,
        key: String::new(),
    })
    .unwrap_or_else(|error| panic!("a server of {capacity}: {error}"))
}

/// `JOIN`, keeping only the seat (not its token).
fn join<'a>(shared: &'a Hub, frame: &str) -> Result<Member<'a>, Error> {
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

/// A full sync: a pose at `x`, out of any fight.
fn sync(epoch: u64, sequence: u32, x: f32) -> Vec<u8> {
    sync_with(epoch, sequence, x, None)
}

/// A full sync: a pose at `x` in `model`.
fn sync_in(epoch: u64, sequence: u32, x: f32, model: u64) -> Vec<u8> {
    let pose = romevi_session::Transform::new([x, 0.0, 0.0], 0.0)
        .expect("pose")
        .with_model(model);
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

/// Send a sync as `member`; the view it is answered with.
fn send(shared: &Hub, member: &Member<'_>, bytes: &[u8]) -> romevi_session::state::View {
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
fn positions(shared: &Hub) -> Vec<f32> {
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
    let key = crate::identity::ticket::Key::stored_in(store).expect("key");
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
    lobby.rewind_waits(FREE_ROAM_WITHIN + Duration::from_secs(1));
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

/// The orders `listener` is pushed for `wait`, each as its name and fields (other packets are
/// passed over).
fn heard(listener: &romevi_link::Listener, wait: Duration) -> Vec<romevi_session::resource::Event> {
    let until = Instant::now() + wait;
    let mut heard = Vec::new();
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        match listener.wait(left) {
            Some(romevi_session::Pushed::Packets(packets)) => {
                heard.extend(crate::heard::orders(packets));
            }
            Some(romevi_session::Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
            None => break,
        }
    }
    heard
}

/// The first order named `name` within 5 s.
fn heard_one(listener: &romevi_link::Listener, name: &str) -> romevi_session::resource::Event {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let left = until
            .checked_duration_since(Instant::now())
            .unwrap_or_else(|| panic!("no {name} arrived"));
        match listener.wait(left) {
            Some(romevi_session::Pushed::Packets(packets)) => {
                let orders = crate::heard::orders(packets);
                if let Some(event) = orders.into_iter().find(|event| event.name == name) {
                    return event;
                }
            }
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
    let ticket = crate::identity::ticket::Key::stored_in(store)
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
        romevi_link::Connection::join_as(address, "root", "", Some(&ticket)).expect("joined");
    let listener = game.listen().expect("push stream");
    // Loading: its story still runs, and no spawn comes.
    let early = heard(&listener, Duration::from_millis(1500));
    assert!(
        !early.iter().any(|event| event.name == "spawn"),
        "{early:?}"
    );
    // Free roam: the spawn the game mode ordered at join arrives.
    game.report_loaded(0).expect("free roam");
    let spawn = heard_one(&listener, "spawn");
    assert_eq!(
        (spawn.args[0]["x"].as_f64(), spawn.args[0]["y"].as_f64()),
        (Some(12.0), Some(34.0))
    );
    // Carried out and answered: the server takes it, and the game mode hears of it.
    let token = spawn.args[0]["token"].as_str().unwrap().to_owned();
    game.push(&romevi_session::packet::ToServer::Spawned(
        romevi_session::order::Spawned { token },
    ))
    .expect("answered");
    heard_one(&listener, "armour");
    drop(listener);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn other_protocol_versions_roles_and_story_frames_are_refused() {
    let server = bind(4);
    let shared = &server.shared;
    let member = join(shared, &format!("JOIN {VERSION} guest first -")).expect("first");
    let current: u32 = VERSION.parse().expect("a numeric protocol version");
    for version in (3..current).chain([current + 1]) {
        assert!(
            matches!(
                join(shared, &format!("JOIN {version} guest other -")),
                Err(Error::Version)
            ),
            "{version}"
        );
    }
    let token = "0123456789abcdef".repeat(2);
    assert!(matches!(
        shared.resume(&format!("RESUME 4 {token}")),
        Err(Error::Version)
    ));
    assert!(matches!(
        join(shared, &format!("JOIN {VERSION} host other -")),
        Err(Error::BadFrame)
    ));
    // The story requests of old protocols are gone.
    for frame in ["STORY duo 32 4", "OBSERVE 1 jason", "PROGRESS 1 1"] {
        assert!(
            matches!(shared.request(&member, frame), Err(Error::BadFrame)),
            "{frame}"
        );
    }
    let roster = shared.state(None).expect("roster");
    assert!(roster.starts_with("STATE free-roam "), "{roster}");
    assert_eq!(parse_snapshot(&roster).expect("parsed").capacity, 4);
}

#[test]
fn a_seat_survives_a_dropped_connection_for_the_grace_time() {
    let server = bind(4);
    let shared = &server.shared;
    let (first, token) = shared
        .join(&format!("JOIN {VERSION} guest first -"))
        .expect("first");
    let other = join(shared, &format!("JOIN {VERSION} guest other -")).expect("other");
    let before = parse_snapshot(&shared.state(None).unwrap()).unwrap();
    let listed = |id: PlayerId| {
        parse_snapshot(&shared.state(None).unwrap())
            .unwrap()
            .players
            .iter()
            .any(|player| player.id == id)
    };
    let id = first.id;
    drop(first);
    assert!(listed(id));

    // Only the seat's own token takes it back, and only in this protocol.
    let unknown = "f".repeat(32);
    assert!(matches!(
        shared.resume(&format!("RESUME {VERSION} {unknown}")),
        Err(Error::Key)
    ));
    assert!(matches!(
        shared.resume(&format!("RESUME {VERSION} not-a-token")),
        Err(Error::BadFrame)
    ));
    assert!(matches!(
        shared.resume(&format!("RESUME 4 {token}")),
        Err(Error::Version)
    ));
    let (back, renewed) = shared
        .resume(&format!("RESUME {VERSION} {token}"))
        .expect("taken back");
    assert_eq!(back.id, id);
    assert_ne!(renewed, token);
    assert_eq!(
        parse_snapshot(&shared.state(None).unwrap())
            .unwrap()
            .world_epoch,
        before.world_epoch
    );
    assert!(matches!(
        shared.resume(&format!("RESUME {VERSION} {token}")),
        Err(Error::Key)
    ));

    // Taken over while the previous member still holds it.
    let (newest, _) = shared
        .resume(&format!("RESUME {VERSION} {renewed}"))
        .expect("taken over");
    let holder = || shared.lobby.lock().unwrap().seats[&id].connection;
    assert_ne!(holder(), back.connection);
    assert_eq!(holder(), newest.connection);
    drop(back);
    assert!(listed(id));

    // Gone past the grace time: the next request's look at the lobby frees the seat.
    drop(newest);
    shared.lobby.lock().unwrap().rewind_departures(GRACE);
    shared.request(&other, "POLL").expect("poll");
    assert!(!listed(id));

    // And the resource thread's tick does the same.
    let other_id = other.id;
    drop(other);
    assert!(listed(other_id));
    {
        let mut lobby = shared.lobby.lock().unwrap();
        lobby.rewind_departures(GRACE);
        lobby.expire(Instant::now());
    }
    assert!(!listed(other_id));
}

#[test]
fn a_dropped_seat_is_kept_for_the_whole_reconnect_window() {
    assert_eq!(GRACE, romevi_session::RECONNECT_WINDOW);
    let server = bind(2);
    let shared = &server.shared;
    let (member, token) = shared
        .join(&format!("JOIN {VERSION} guest player -"))
        .expect("joined");
    let id = member.id;
    drop(member);
    shared
        .lobby
        .lock()
        .unwrap()
        .rewind_departures(romevi_session::RECONNECT_WINDOW - Duration::from_secs(1));
    let (back, token) = shared
        .resume(&format!("RESUME {VERSION} {token}"))
        .expect("within the window");
    assert_eq!(back.id, id);
    drop(back);
    shared
        .lobby
        .lock()
        .unwrap()
        .rewind_departures(romevi_session::RECONNECT_WINDOW);
    assert!(matches!(
        shared.resume(&format!("RESUME {VERSION} {token}")),
        Err(Error::Key)
    ));
}

#[test]
fn members_get_checked_motion_and_only_nearby_players() {
    let server = bind(4);
    let shared = &server.shared;
    let near = join(shared, &format!("JOIN {VERSION} guest near -")).expect("near");
    let far = join(shared, &format!("JOIN {VERSION} guest far -")).expect("far");
    let other = join(shared, &format!("JOIN {VERSION} guest other -")).expect("other");
    let epoch = parse_snapshot(&shared.state(None).unwrap())
        .unwrap()
        .world_epoch;
    for (member, x) in [(&near, 0.0), (&far, 500.0), (&other, 50.0)] {
        shared
            .request(member, &format!("LOADED {epoch} {FREE_ROAM}"))
            .expect("loaded");
        send(shared, member, &sync(epoch, 1, x));
    }
    // Whom a view shows with a pose, by name.
    let names = |view: romevi_session::state::View| -> Vec<String> {
        let lobby = shared.lobby.lock().unwrap();
        view.players
            .iter()
            .filter(|(_, sample)| sample.is_some())
            .map(|(id, _)| lobby.players[id].name.clone())
            .collect()
    };
    let seen = |member: &Member<'_>, x: f32| names(send(shared, member, &sync(epoch, 2, x)));
    assert_eq!(seen(&near, 0.0), ["other"]);
    assert!(seen(&far, 500.0).is_empty());
    assert_eq!(seen(&other, 50.0), ["near"]);

    // An impossible jump is not kept.
    send(shared, &near, &sync(epoch, 3, 5000.0));
    assert_eq!(positions(shared), [0.0, 500.0, 50.0]);

    // A game that has not reported the world sees nobody.
    let late = join(shared, &format!("JOIN {VERSION} guest late -")).expect("late");
    assert!(send(shared, &late, &sync(epoch, 1, 0.0)).players.is_empty());

    // The roster names everyone and carries no state.
    let roster = parse_snapshot(&shared.state(None).unwrap()).unwrap();
    assert_eq!(roster.players.len(), 4);
    assert!(roster.players.iter().all(|player| player.motion.is_none()));
}

/// The pose `view` shows of `id`, if it shows one.
fn pose_of(view: &romevi_session::state::View, id: PlayerId) -> Option<romevi_session::Transform> {
    let (_, sample) = view.players.iter().find(|(listed, _)| *listed == id)?;
    Some(sample.as_ref()?.unpack().expect("a sample that reads"))
}

#[test]
fn a_spawned_player_is_first_shown_in_the_model_of_their_last_sample() {
    const MODEL: u64 = 0x0000_7F3A_C0DE_0042;
    let server = bind(4);
    let shared = &server.shared;
    let known = join(shared, &format!("JOIN {VERSION} guest known -")).expect("known");
    let silent = join(shared, &format!("JOIN {VERSION} guest silent -")).expect("silent");
    let viewer = join(shared, &format!("JOIN {VERSION} guest viewer -")).expect("viewer");
    let epoch = parse_snapshot(&shared.state(None).unwrap())
        .unwrap()
        .world_epoch;
    for member in [&known, &silent, &viewer] {
        shared
            .request(member, &format!("LOADED {epoch} {FREE_ROAM}"))
            .expect("loaded");
    }
    // `known` plays in a model; `silent` never sends a sample.
    send(shared, &known, &sync_in(epoch, 1, 0.0, MODEL));
    let before = send(shared, &viewer, &sync(epoch, 1, 10.0));
    assert_eq!(
        pose_of(&before, known.id).map(|pose| pose.model()),
        Some(MODEL)
    );

    // A resource spawns both: the server despawns them first, which clears their motion...
    {
        let mut lobby = shared.lobby.lock().unwrap();
        for id in [known.id, silent.id] {
            lobby.despawned(id);
            assert!(lobby.players[&id].motion.is_none());
            assert!(!lobby.seats[&id].spawned);
        }
        assert_eq!(
            lobby.seats[&known.id].model, MODEL,
            "the seat keeps the model"
        );
    }
    let hidden = send(shared, &viewer, &sync(epoch, 2, 10.0));
    assert!(pose_of(&hidden, known.id).is_none());
    assert!(pose_of(&hidden, silent.id).is_none());

    // ...then their games confirm the spawns, and the others get a first pose for each.
    let at = |x: f32| romevi_session::Transform::new([x, 0.0, 0.0], 0.0).unwrap();
    {
        let mut lobby = shared.lobby.lock().unwrap();
        assert!(lobby.placed(known.id, at(5.0), Instant::now()));
        assert!(lobby.placed(silent.id, at(6.0), Instant::now()));
    }
    let after = send(shared, &viewer, &sync(epoch, 3, 10.0));
    let first = pose_of(&after, known.id).expect("known is shown");
    assert_eq!((first.model(), first.position()[0]), (MODEL, 5.0));
    let first = pose_of(&after, silent.id).expect("silent is shown");
    assert_eq!((first.model(), first.position()[0]), (0, 6.0));

    // The next accepted sample is remembered in its turn.
    send(shared, &known, &sync_in(epoch, 2, 5.0, MODEL + 1));
    assert_eq!(
        shared.lobby.lock().unwrap().seats[&known.id].model,
        MODEL + 1
    );
}

#[test]
fn a_sign_in_ticket_puts_the_profile_name_on_the_player() {
    let server = bind(4);
    let shared = &server.shared;
    // Without accounts a ticket proves nothing and is not looked at.
    let _early = join(shared, &format!("JOIN {VERSION} guest early - t1.1.1.00"))
        .expect("not checked without accounts");
    server.set_accounts(
        auth::Auth::new(accounts::Store::in_memory(), auth::portal::testing::keys())
            .expect("accounts"),
    );
    let store = shared.accounts.get().expect("accounts on").store();
    let profile = store
        .sign_in("account-autumn", "Autumn Leaf", 0)
        .expect("profile");
    let key = crate::identity::ticket::Key::stored_in(store).expect("key");
    let member = join(
        shared,
        &format!(
            "JOIN {VERSION} guest framed - {}",
            key.issue(profile.id, u64::MAX / 2)
        ),
    )
    .expect("signed in");
    {
        let lobby = shared.lobby.lock().unwrap();
        assert_eq!(lobby.players[&member.id].name, "Autumn_Leaf");
        assert_eq!(lobby.seats[&member.id].profile, Some(profile.id));
    }
    let expired = key.issue(profile.id, 1);
    for ticket in [expired.as_str(), "t1.4d.ffffffff.00", "nonsense"] {
        assert!(
            matches!(
                join(shared, &format!("JOIN {VERSION} guest late - {ticket}")),
                Err(Error::Ticket)
            ),
            "{ticket}"
        );
    }
    join(shared, &format!("JOIN {VERSION} guest plain -")).expect("no ticket");
}

#[test]
fn keys_match_only_when_every_byte_does() {
    assert!(key_matches("a-key-of-sixteen", "a-key-of-sixteen"));
    assert!(key_matches("", ""));
    for other in ["b-key-of-sixteen", "a-key-oF-sixteen", "a-key-of-sixteeN"] {
        assert!(!key_matches("a-key-of-sixteen", other), "{other}");
    }
    assert!(!key_matches("a-key-of-sixteen", "a-key-of-sixtee"));
    assert!(!key_matches("a-key-of-sixteen", "a-key-of-sixteen!"));
    assert!(!key_matches("", "x"));
}

#[test]
fn a_dropped_seat_without_a_live_lease_is_freed_at_once() {
    let server = bind(4);
    server.require_launcher();
    let shared = &server.shared;
    let leased = |name: &str| {
        let lease = shared.launchers.issue(None).expect("a lease");
        join(shared, &format!("JOIN {VERSION} guest {name} - {lease}")).expect(name)
    };
    let kept = leased("kept");
    let gone = leased("gone");
    let (kept_id, gone_id) = (kept.id, gone.id);
    // Its launcher's lease is no longer one the server knows.
    let lease = Some(format!("l1.{}", "0".repeat(64)));
    shared.world(|world| world.seats.get_mut(&gone_id).unwrap().link.launcher = lease);
    drop(gone);
    drop(kept);
    let lobby = shared.lobby.lock().unwrap();
    assert!(!lobby.seats.contains_key(&gone_id));
    assert!(!lobby.players.contains_key(&gone_id));
    let seat = &lobby.seats[&kept_id];
    assert!(seat.left.is_some());
    assert_eq!(seat.connection, 0);
}

#[test]
fn a_join_takes_a_lease_alone_or_after_a_ticket_and_nothing_more() {
    let server = bind(4);
    server.require_launcher();
    let shared = &server.shared;
    let lease = || shared.launchers.issue(None).expect("a lease");
    let first = lease();
    assert!(first.starts_with("l1."), "{first}");
    let alone =
        join(shared, &format!("JOIN {VERSION} guest alone - {first}")).expect("a lease alone");
    let second = lease();
    let after = join(
        shared,
        &format!("JOIN {VERSION} guest after - t1.1.1.00 {second}"),
    )
    .expect("a ticket, then a lease");
    {
        let lobby = shared.lobby.lock().unwrap();
        assert_eq!(
            lobby.seats[&alone.id].link.launcher.as_deref(),
            Some(first.as_str())
        );
        assert_eq!(
            lobby.seats[&after.id].link.launcher.as_deref(),
            Some(second.as_str())
        );
    }
    let third = lease();
    for frame in [
        format!("JOIN {VERSION} guest extra - t1.1.1.00 {third} more"),
        format!("JOIN {VERSION} guest extra - {third} more"),
    ] {
        assert!(
            matches!(join(shared, &frame), Err(Error::BadFrame)),
            "{frame}"
        );
    }
    // No lease, no seat.
    assert!(matches!(
        join(shared, &format!("JOIN {VERSION} guest bare -")),
        Err(Error::Launcher)
    ));
}

#[test]
fn a_join_needs_the_key_a_profile_of_its_own_and_room() {
    let key = "a-key-of-sixteen";
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 2,
        key: key.into(),
    })
    .expect("a server with a key");
    let shared = &server.shared;
    for wrong in ["-", "a-key-of-sixteeN"] {
        assert!(
            matches!(
                join(shared, &format!("JOIN {VERSION} guest a {wrong}")),
                Err(Error::Key)
            ),
            "{wrong}"
        );
    }
    // One seat a profile.
    server.set_accounts(
        auth::Auth::new(accounts::Store::in_memory(), auth::portal::testing::keys())
            .expect("accounts"),
    );
    let store = shared.accounts.get().expect("accounts on").store();
    let profile = store.sign_in("account-twice", "Twice", 0).expect("profile");
    let ticket = crate::identity::ticket::Key::stored_in(store)
        .expect("key")
        .issue(profile.id, u64::MAX / 2);
    let first = join(shared, &format!("JOIN {VERSION} guest a {key} {ticket}")).expect("the key");
    assert!(matches!(
        join(shared, &format!("JOIN {VERSION} guest b {key} {ticket}")),
        Err(Error::Ticket)
    ));
    let second = join(shared, &format!("JOIN {VERSION} guest b {key}")).expect("room for two");
    assert_eq!((first.id.get(), second.id.get()), (1, 2));
    // A full server refuses before an id is used.
    assert!(matches!(
        join(shared, &format!("JOIN {VERSION} guest c {key}")),
        Err(Error::Full)
    ));
    let freed = second.id;
    drop(second);
    shared.lobby.lock().unwrap().remove(freed);
    let third = join(shared, &format!("JOIN {VERSION} guest c {key}")).expect("a free seat");
    assert_eq!(third.id.get(), 3);
}

#[test]
fn a_report_of_an_older_world_is_answered_and_changes_nothing() {
    let server = bind(2);
    let shared = &server.shared;
    let member = join(shared, &format!("JOIN {VERSION} guest player -")).expect("joined");
    shared.lobby.lock().unwrap().world_epoch = 2;
    let loaded = || shared.lobby.lock().unwrap().seats[&member.id].loaded;
    assert_eq!(
        shared
            .request(&member, &format!("LOADED 1 {FREE_ROAM}"))
            .expect("an older world"),
        "OK"
    );
    assert_eq!(loaded(), None);
    assert_eq!(
        shared
            .request(&member, &format!("LOADED 2 {FREE_ROAM}"))
            .expect("this world"),
        "OK"
    );
    assert_eq!(loaded(), Some(2));
}

#[test]
fn the_roster_lists_everyone_in_id_order_with_the_slots_now() {
    let server = bind(3);
    let shared = &server.shared;
    let a = join(shared, &format!("JOIN {VERSION} guest a -")).expect("a");
    let b = join(shared, &format!("JOIN {VERSION} guest b -")).expect("b");
    let _c = join(shared, &format!("JOIN {VERSION} guest c -")).expect("c");
    // b's connection drops: still listed, in its place.
    drop(b);
    assert_eq!(
        shared.state(None).unwrap(),
        "STATE free-roam 4 0 3 1:guest:a 2:guest:b 3:guest:c"
    );
    shared.capacity.store(5, Ordering::Release);
    assert_eq!(
        shared.state(Some(a.id)).unwrap(),
        "STATE free-roam 4 0 5 1:guest:a 2:guest:b 3:guest:c"
    );
}

/// A stream of `link` to the server, served on a thread of its own.
fn open(
    server: &Server,
    link: &Arc<Link>,
) -> (
    Wire<romevi_link::memory::Pipe>,
    thread::JoinHandle<Result<(), Error>>,
) {
    let (ours, theirs) = romevi_link::memory::pipe();
    let (shared, link) = (Arc::clone(&server.shared), Arc::clone(link));
    let side = thread::spawn(move || shared.serve_wire(Wire::over(theirs)?, &link));
    (Wire::over(ours).unwrap(), side)
}

#[test]
fn a_blob_piece_starts_at_most_at_the_end_of_its_file() {
    let server = bind(2);
    let link = Arc::new(Link::new(None));
    let (mut control, _session) = open(&server, &link);
    control
        .write(&format!("JOIN {VERSION} {PLAYER_ROLE} reader -"))
        .unwrap();
    assert!(control.read().unwrap().starts_with("JOINED "));
    let bytes = vec![7u8; 100];
    let name = romevi_session::resource::hash(&bytes);
    {
        let mut blobs = server.shared.blobs.write().unwrap();
        let mut all = (**blobs).clone();
        all.insert(name.clone(), Arc::new(bytes));
        *blobs = Arc::new(all);
    }
    let (mut files, _serving) = open(&server, &link);
    files.write(&format!("FILES {VERSION}")).unwrap();
    assert_eq!(files.read().unwrap(), "FILES");
    files.write(&format!("BLOB {name} 101")).unwrap();
    assert_eq!(files.read().unwrap(), "ERROR frame");
    files.write(&format!("BLOB {name} 100")).unwrap();
    assert_eq!(files.read().unwrap(), "DATA 0");
    files.write(&format!("BLOB {name} 90")).unwrap();
    assert_eq!(files.read_data().unwrap(), [7u8; 10]);
}
