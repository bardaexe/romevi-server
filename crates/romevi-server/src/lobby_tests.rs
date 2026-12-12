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

fn sync(epoch: u64, sequence: u32, x: f32) -> String {
    format!(
        "SYNC {epoch} {sequence} {:08x} 00000000 00000000 00000000 00000000 00000000 00000000 0 0 - -",
        x.to_bits()
    )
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
        "JOIN 14 guest guest -",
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
    lobby
        .request(&near, &sync(epoch, 1, 0.0))
        .expect("near pose");
    lobby
        .request(&far, &sync(epoch, 1, 500.0))
        .expect("far pose");
    lobby
        .request(&other, &sync(epoch, 1, 50.0))
        .expect("other pose");

    // When: each asks for the world.
    let seen = |member: &Member<'_>| {
        parse_snapshot(&lobby.request(member, "POLL").expect("poll"))
            .expect("wire")
            .players
            .iter()
            .filter(|player| player.motion.is_some())
            .map(|player| player.name.clone())
            .collect::<Vec<_>>()
    };

    // Then: members see themselves and players within the radius;
    // inspection sees everyone.
    assert_eq!(seen(&near), ["near", "other"]);
    assert_eq!(seen(&far), ["far"]);
    assert_eq!(seen(&other), ["near", "other"]);

    // And: an impossible jump is not stored.
    lobby.request(&near, &sync(epoch, 2, 5000.0)).expect("jump");
    let positions: Vec<f32> = parse_snapshot(&lobby.state(None).expect("state"))
        .expect("wire")
        .players
        .iter()
        .map(|player| {
            player
                .motion
                .and_then(|m| m.transform)
                .expect("pose")
                .position()[0]
        })
        .collect();
    assert_eq!(positions, [0.0, 500.0, 50.0]);

    // And: a member that has not loaded the current world sees nobody.
    let late = join(lobby, &format!("JOIN {VERSION} guest late -")).expect("late");
    assert!(seen(&late).is_empty());
}

/// A `SYNC` whose pose carries health, wanted level and action flags.
fn sync_fighting(epoch: u64, sequence: u32, x: f32, health: u16, wanted: u8, flags: u16) -> String {
    let pose = romevi_session::Transform::new([x, 0.0, 0.0], 0.0)
        .expect("pose")
        .with_action(romevi_session::Action {
            flags,
            ..romevi_session::Action::default()
        })
        .expect("action")
        .with_combat(Some(romevi_session::Combat {
            wanted,
            weapon: 0,
            health,
            aim: None,
        }))
        .expect("combat");
    let mut frame = format!("SYNC {epoch}");
    Motion {
        sequence,
        transform: Some(pose),
    }
    .write(' ', &mut frame)
    .expect("ascii");
    frame
}

#[test]
fn the_server_keeps_health_and_wanted_levels_and_crimes_done_together() {
    // Given: a and b stand together, unhurt and not wanted; b is aiming.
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
    lobby
        .request(&a, &sync_fighting(epoch, 1, 0.0, 200, 0, 0))
        .expect("a");
    lobby
        .request(
            &b,
            &sync_fighting(epoch, 1, 10.0, 200, 0, romevi_session::action::AIMING),
        )
        .expect("b aims");
    let combat = |member: &Member<'_>, of: PlayerId| {
        parse_snapshot(&lobby.request(member, "POLL").expect("state"))
            .expect("wire")
            .players
            .iter()
            .find(|player| player.id == of)
            .and_then(|player| player.motion?.transform?.combat())
            .expect("combat")
    };

    // When: a's own world hurts it, and its game then claims full health at once.
    lobby
        .request(&a, &sync_fighting(epoch, 2, 0.0, 120, 0, 0))
        .expect("a is hurt");
    lobby
        .request(&a, &sync_fighting(epoch, 3, 0.0, 200, 0, 0))
        .expect("a claims full health");
    // Then: a's health is the server's, risen only as fast as it may.
    assert!(combat(&a, a.id).health < 200);
    assert_eq!(combat(&b, a.id).health, combat(&a, a.id).health);

    // When: a's wanted level rises while b, who just aimed, stands near.
    lobby
        .request(&a, &sync_fighting(epoch, 4, 0.0, 200, 3, 0))
        .expect("a's crime");
    // Then: the crime is b's too, and b's game is told.
    assert_eq!(combat(&a, a.id).wanted, 3);
    assert_eq!(combat(&b, b.id).wanted, 3);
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
