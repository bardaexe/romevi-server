// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One player's game systems: what a resource set for them, laid over the owner's switches in
//! what their game is sent, and sent at once.
use crate::app::{Seat, SeatLink};
use crate::net::push::WorldSent;
use crate::resources::Outgoing;
use crate::world::features::rules::Scope;
use crate::world::rules::systems::Refused;
use romevi_session::{PlayerId, Wire};
use std::time::Instant;

fn server() -> crate::Server {
    crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

/// A seat for player `number`, and the push stream's channel the server sends it on.
fn seat(
    server: &crate::Server,
    number: u64,
) -> (PlayerId, crate::resources::push_queue::PushReceiver) {
    let id = PlayerId::new(number);
    let hub = &server.shared;
    hub.world(|lobby| {
        let link = SeatLink::new(format!("token-{number}"), None);
        let connection = lobby.connect();
        lobby
            .seats
            .insert(id, Seat::new(link, connection, Instant::now()));
    });
    let (send, pushed) = crate::resources::push_queue::channel();
    hub.streams.lock().unwrap().insert(id, (number, send));
    (id, pushed)
}

/// `lobby`'s rule for player `id`.
fn set(hub: &crate::app::Hub, id: PlayerId, name: &str, on: Option<bool>) -> Result<(), Refused> {
    hub.set_game_system("lobby", Scope::Player(id), name, on)
}

/// Put player `id` (a seat without a player on the roster) in routing bucket `bucket`.
fn move_to(hub: &crate::app::Hub, id: PlayerId, bucket: u32) {
    use crate::world::routing::Sky;
    hub.world(|lobby| {
        lobby
            .entities
            .routing
            .put(id, bucket, Sky::NOON, Instant::now())
    });
}

fn set_convar(server: &crate::Server, name: &str, value: &str) {
    server
        .shared
        .convars
        .write()
        .unwrap()
        .insert(name.into(), value.into());
}

#[test]
fn an_override_wins_and_nil_gives_back_the_owner_s_switch() {
    let server = server();
    let hub = &server.shared;
    let (id, pushed) = seat(&server, 1);
    set_convar(&server, "atms", "off");
    assert_eq!(hub.features_for(id), hub.features());
    set(hub, id, "phone", Some(false)).unwrap();
    set(hub, id, "atms", Some(true)).unwrap();
    let theirs = hub.features_for(id);
    assert_eq!(theirs.switch("phone"), Some(false));
    assert_eq!(theirs.switch("atms"), Some(true));
    // Their game is sent its features again at once, once a change.
    assert!(matches!(pushed.try_recv(), Ok(Outgoing::World)));
    assert!(matches!(pushed.try_recv(), Ok(Outgoing::World)));
    assert!(pushed.try_recv().is_err());
    // Nil: the owner's switch again, whatever it is by then.
    set(hub, id, "atms", None).unwrap();
    assert_eq!(hub.features_for(id).switch("atms"), Some(false));
    set_convar(&server, "atms", "on");
    assert_eq!(hub.features_for(id).switch("atms"), Some(true));
    assert_eq!(hub.features_for(id).switch("phone"), Some(false));
}

#[test]
fn unknown_names_and_players_who_are_gone_are_refused() {
    let server = server();
    let hub = &server.shared;
    let (id, _pushed) = seat(&server, 1);
    assert_eq!(
        set(hub, id, "phnoe", Some(false)),
        Err(Refused::Unknown { closest: "phone" })
    );
    // The map's switches are the owner's alone.
    assert!(matches!(
        set(hub, id, "map_revealed", Some(false)),
        Err(Refused::Unknown { .. })
    ));
    assert_eq!(
        set(hub, PlayerId::new(9), "phone", Some(false)),
        Err(Refused::Gone)
    );
    // An unknown name changed nothing.
    assert_eq!(hub.features_for(id), hub.features());
}

#[test]
fn overrides_go_with_the_player_and_reach_no_one_else() {
    let server = server();
    let hub = &server.shared;
    let (one, _first) = seat(&server, 1);
    let (two, second) = seat(&server, 2);
    set(hub, one, "weapon_wheel", Some(false)).unwrap();
    assert_eq!(hub.features_for(one).switch("weapon_wheel"), Some(false));
    assert_eq!(hub.features_for(two), hub.features());
    // The other player's stream was not told anything.
    assert!(second.try_recv().is_err());
    // Gone with the seat: a player who comes later under the same id has the owner's.
    hub.world(|lobby| lobby.remove(one));
    assert_eq!(hub.features_for(one), hub.features());
    seat(&server, 1);
    assert_eq!(hub.features_for(one), hub.features());
}

#[test]
fn a_console_set_or_an_override_makes_the_push_due_at_once() {
    let server = server();
    let hub = &server.shared;
    let (id, _pushed) = seat(&server, 1);
    let (ours, _theirs) = romevi_link::memory::pipe();
    let mut wire = Wire::over(ours).unwrap();
    let mut sent = WorldSent::default();
    hub.push_world(&mut wire, id, &mut sent).unwrap();
    let sent_features = |sent: &WorldSent| sent.with.map(|(_, features, _)| features);
    assert_eq!(sent_features(&sent), Some(hub.features()));
    // Nothing changed and the clock is not due: nothing is sent again.
    let before = sent.at;
    hub.push_world(&mut wire, id, &mut sent).unwrap();
    assert_eq!(sent.at, before);
    // `set phone off` on the console: due at the next pass, not at the next minute.
    set_convar(&server, "phone", "off");
    hub.push_world(&mut wire, id, &mut sent).unwrap();
    assert_eq!(
        sent_features(&sent).and_then(|features| features.switch("phone")),
        Some(false)
    );
    set(hub, id, "emote_wheel", Some(false)).unwrap();
    hub.push_world(&mut wire, id, &mut sent).unwrap();
    assert_eq!(
        sent_features(&sent).and_then(|features| features.switch("emote_wheel")),
        Some(false)
    );
}

#[test]
fn a_bucket_s_rule_reaches_its_players_and_a_player_s_own_beats_it() {
    let server = server();
    let hub = &server.shared;
    let (one, first) = seat(&server, 1);
    let (two, second) = seat(&server, 2);
    move_to(hub, one, 7);
    while first.try_recv().is_ok() {}
    hub.set_game_system("match", Scope::Bucket(7), "phone", Some(false))
        .unwrap();
    assert_eq!(hub.features_for(one).switch("phone"), Some(false));
    assert_eq!(hub.features_in_bucket(7).switch("phone"), Some(false));
    assert_eq!(hub.features_for(two), hub.features());
    assert!(matches!(first.try_recv(), Ok(Outgoing::World)));
    assert!(second.try_recv().is_err(), "bucket 0 was not told");
    // Their own rule wins; back in bucket 0 they keep it, and the bucket's is gone for them.
    set(hub, one, "phone", Some(true)).unwrap();
    assert_eq!(hub.features_for(one).switch("phone"), Some(true));
    hub.set_game_system("match", Scope::Bucket(7), "atms", Some(false))
        .unwrap();
    move_to(hub, one, 0);
    assert_eq!(hub.features_for(one).switch("atms"), Some(true));
    assert_eq!(hub.features_for(one).switch("phone"), Some(true));
    // A bucket closed forgets its rules.
    hub.delete_bucket(7).unwrap();
    assert_eq!(hub.features_in_bucket(7), hub.features());
}

#[test]
fn a_resource_that_stops_takes_its_rules_with_it() {
    let server = server();
    let hub = &server.shared;
    let (id, pushed) = seat(&server, 1);
    hub.set_game_system("first", Scope::Player(id), "phone", Some(false))
        .unwrap();
    hub.set_game_system("second", Scope::Player(id), "phone", Some(true))
        .unwrap();
    hub.set_game_system("second", Scope::Bucket(0), "atms", Some(false))
        .unwrap();
    while pushed.try_recv().is_ok() {}
    hub.resource_stopped("second");
    // The first resource's rule counts again; the bucket's is gone. Their game is told.
    assert_eq!(hub.features_for(id).switch("phone"), Some(false));
    assert_eq!(hub.features_for(id).switch("atms"), Some(true));
    assert!(matches!(pushed.try_recv(), Ok(Outgoing::World)));
    // A bucket's rule needs no player: a player who comes later is told it.
    hub.set_game_system("third", Scope::Bucket(0), "atms", Some(false))
        .unwrap();
    let (later, _) = seat(&server, 2);
    assert_eq!(hub.features_for(later).switch("atms"), Some(false));
}
