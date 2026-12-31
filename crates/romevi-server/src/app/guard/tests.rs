// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The anti-cheat through the hub, with a signed-in player: what it is told, and what its word
//! does under the owner's settings.
use std::sync::Arc;

use romevi_guard_api::facts::{Asked, effect};
use romevi_guard_api::signal::{Category, Level, Source};
use romevi_guard_api::{Fact, Signal};
use romevi_session::order::{Condition, Refused, Teleport};
use romevi_session::packet::ToServer;
use romevi_session::{Error, Order, VERSION};

use super::*;
use crate::guard::flags::Who;
use crate::guard::holds::What;
use crate::guard::orders;
use crate::identity::auth::portal::testing;
use crate::identity::ticket::Key;
use crate::store::accounts::Store;
use crate::world::decisions::Decisions;
use crate::{Server, ServerOptions};

/// The portal account of the player.
const ACCOUNT: &str = "account-one";

/// A server with one signed-in player: it, their id and their profile.
fn playing() -> (Server, PlayerId, u64) {
    let server = Server::bind_accounts(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let store = Store::in_memory();
    let profile = store.sign_in(ACCOUNT, "One", 1).unwrap().id;
    let ticket = Key::stored_in(&store).unwrap().issue(profile, u64::MAX / 2);
    server.set_accounts(testing::auth(store).unwrap());
    let hub = &server.shared;
    let lease = hub.launchers.issue(Some(profile)).unwrap();
    let (id, _, _) = {
        let (member, _) = hub
            .join(&format!("JOIN {VERSION} guest One - {ticket} {lease}"))
            .unwrap();
        let seat = (member.id, member.connection, ());
        // The seat stays held after the control stream's part of the test is over.
        std::mem::forget(member);
        seat
    };
    (server, id, profile)
}

fn set(hub: &Hub, name: &str, value: &str) {
    let mut variables = hub.convars.write().unwrap();
    variables.insert(name.to_owned(), value.to_owned());
}

fn signal(number: u8, seat: PlayerId, account: u64, level: Level) -> Signal {
    Signal {
        id: [number; 16],
        source: Source::ServerDetector,
        code: 9,
        category: Category::Movement,
        level,
        account,
        seat: seat.get(),
        connection: 1,
        at: 1000,
        server_at: 0,
        count: 1,
        window_ms: 0,
        prevented: false,
        evidence: None,
        detector_version: 1,
        config_version: 1,
        context: Vec::new(),
    }
}

/// What the anti-cheat was told since the feed opened, by player.
fn told(hub: &Hub) -> Vec<(u64, Fact)> {
    let records = hub.guard.feed.next().unwrap();
    let read = |record| (Fact::of(record).unwrap().unwrap(), record.player);
    records
        .iter()
        .map(read)
        .map(|(fact, player)| (player, fact))
        .collect()
}

#[test]
fn a_new_server_records_what_it_is_told_and_flags_and_bans_nobody() {
    let (server, id, profile) = playing();
    let hub = &server.shared;
    hub.library_signal(signal(1, id, profile, Level::Proof));
    assert_eq!(hub.flag_store().signals(profile).len(), 1);
    assert!(hub.flags_of(Who::Account(profile)).is_empty());
    let accounts = hub.accounts.get().unwrap();
    assert!(!accounts.store().is_banned(profile, 1).unwrap());
    assert!(hub.world(|world| world.seats.contains_key(&id)));
}

#[test]
fn a_confirmed_player_is_banned_from_the_server_and_an_owner_may_undo_it() {
    let (server, id, profile) = playing();
    let hub = &server.shared;
    set(hub, "anticheat_mode", "live");
    set(hub, "anticheat_on_confirmed", "ban");
    hub.library_signal(signal(1, id, profile, Level::Strong));
    let who = Who::Account(profile);
    assert_eq!(hub.flags_of(who), [("movement", "suspect")]);
    let here = || hub.world(|world| world.seats.contains_key(&id));
    assert!(here(), "nothing is done to a suspect by default");

    let connection = hub.world(|world| world.seats[&id].connection);
    hub.library_signal(signal(2, id, profile, Level::Proof));
    assert_eq!(hub.flags_of(who), [("movement", "confirmed")]);
    let store = hub.accounts.get().unwrap().store();
    assert!(store.is_banned(profile, 1).unwrap() && !here());
    // Their game hears that they are banned, and no more.
    assert!(matches!(hub.removals.take(connection), Some(Error::Banned)));

    assert_eq!(hub.clear_flags(who, None), 1);
    assert!(store.unban_account(profile).unwrap());
    assert!(hub.flag_store().flags().unwrap().is_empty());
}

#[test]
fn one_who_left_before_the_word_came_is_banned_all_the_same() {
    let (server, id, profile) = playing();
    let hub = &server.shared;
    set(hub, "anticheat_mode", "live");
    set(hub, "anticheat_on_confirmed", "ban");
    hub.world(|world| world.remove(id));
    hub.library_signal(signal(1, id, profile, Level::Proof));
    let store = hub.accounts.get().unwrap().store();
    assert!(store.is_banned(profile, 1).unwrap());
}

#[test]
fn a_kick_says_nothing_of_the_reason() {
    let (server, id, profile) = playing();
    let hub = &server.shared;
    set(hub, "anticheat_mode", "live");
    set(hub, "anticheat_on_confirmed", "kick");
    let connection = hub.world(|world| world.seats[&id].connection);
    hub.library_signal(signal(1, id, profile, Level::Proof));
    let Some(Error::Kicked(Some(shown))) = hub.removals.take(connection) else {
        panic!("not kicked");
    };
    assert_eq!(shown, "Removed by the server.");
}

#[test]
fn a_signal_about_someone_else_or_in_another_s_name_is_dropped() {
    let (server, id, profile) = playing();
    let hub = &server.shared;
    set(hub, "anticheat_mode", "live");
    hub.library_signal(signal(1, id, profile + 1, Level::Strong));
    for source in [Source::Resource, Source::Admin, Source::Portal] {
        hub.library_signal(Signal {
            source,
            ..signal(2, id, profile, Level::Strong)
        });
    }
    assert!(hub.guard.flags().everyone().is_empty());
}

#[test]
fn flags_are_there_again_after_a_restart() {
    let world = crate::store::world_file::TestWorld::new("guard");
    let (server, id, profile) = playing();
    server.shared.open_flags(&world.open()).unwrap();
    set(&server.shared, "anticheat_mode", "live");
    server
        .shared
        .library_signal(signal(1, id, profile, Level::Suspicion));
    drop(server);
    let (server, ..) = playing();
    server.shared.open_flags(&world.open()).unwrap();
    let flags = server.shared.flags_of(Who::Account(profile));
    assert_eq!(flags, [("movement", "watch")]);
}

#[test]
fn what_the_server_does_to_a_player_is_told_with_what_it_explains() {
    let (server, id, _) = playing();
    let hub = &server.shared;
    hub.guard.feed.open();
    let position = [1.0, 2.0, 3.0];
    let mut decisions = Decisions::default();
    decisions.order(
        [id],
        &Order::Teleport(Teleport {
            position,
            heading: None,
        }),
    );
    decisions.order([id], &Order::Refused(Refused { target: 5, code: 4 }));
    let invincible = romevi_session::entity::player_flag::INVINCIBLE;
    decisions.order([id], &Order::Condition(Condition { flags: invincible }));
    hub.dispatch(decisions);
    let me = id.get();
    let facts = told(hub);
    assert_eq!(
        facts[0],
        (me, orders::expected(effect::MOVES, Some(position)))
    );
    let answer = Fact::Answered {
        what: Asked::Hit,
        target: 5,
        code: 4,
    };
    assert_eq!(facts[1], (me, answer));
    assert!(matches!(facts[2].1, Fact::Holding { on: true, .. }));

    // One that starts anew hears who is here and what still goes on for them.
    hub.exempt((me, What::Flight), None, None).unwrap();
    hub.guard.feed.open();
    hub.guard_began();
    let facts = told(hub);
    assert!(matches!(
        facts[0].1,
        Fact::Seat {
            stage: Stage::Joined,
            ..
        }
    ));
    let stated = |fact: &(u64, Fact)| matches!(fact.1, Fact::Holding { stated: true, .. });
    assert_eq!(facts.len(), 3);
    assert_eq!(facts.iter().filter(|fact| stated(fact)).count(), 1);
}

/// By default nothing is started, even with an anti-cheat beside the server.
#[test]
fn by_default_an_anti_cheat_beside_the_server_is_not_started() {
    let folder = std::env::temp_dir().join(format!("romevi-beside-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(crate::guard::host::FILE), b"none").unwrap();
    let (server, ..) = playing();
    let program = folder.join("romevi-server");
    let untouched = server.shared.anti_cheat(&program);
    set(&server.shared, "anticheat_mode", "live");
    let asked = server.shared.anti_cheat(&program);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(untouched, None);
    assert!(asked.is_some());
}

/// A server as it comes: no anti-cheat lies beside it.
#[test]
fn without_an_anti_cheat_a_join_is_told_to_nobody_and_nothing_is_kept() {
    let server = std::env::current_exe().unwrap();
    assert_eq!(Program::beside(&server), None, "no process is started");
    let (server, id, profile) = playing();
    let hub = &server.shared;
    let data = romevi_session::guard::wrap(&[1, 2, 3]).unwrap();
    hub.guard_packet(id, &ToServer::GuardNote { data });
    hub.guard_began();
    assert!(!hub.guard.feed.is_open());
    assert_eq!(hub.guard.feed.counts(), Default::default());
    assert!(hub.flag_store().signals(profile).is_empty());
}

#[test]
fn words_of_the_player_s_pc_pass_through_unread_and_no_faster_than_they_may() {
    let (server, id, _) = playing();
    let hub = &server.shared;
    hub.guard.feed.open();
    let data = romevi_session::guard::wrap(&[1, 2, 3]).unwrap();
    for _ in 0..10 {
        hub.guard_packet(id, &ToServer::GuardNote { data: data.clone() });
    }
    let facts = told(hub);
    let most = romevi_session::guard::MAX_NOTES_PER_SECOND;
    // A second may go by while they are sent.
    assert!((most..=2 * most).contains(&facts.len()), "{}", facts.len());
    let body = vec![1, 2, 3];
    assert_eq!(facts[0], (id.get(), Fact::Note { body }));
}

#[test]
fn an_exemption_ends_with_its_time_and_with_its_player() {
    let (server, id, _) = playing();
    let hub = &server.shared;
    let me = id.get();
    let lasts = Some(Duration::from_secs(5));
    let one = hub.exempt((me, What::Speed), Some("a"), lasts).unwrap();
    let two = hub.exempt((me, What::Health), Some("a"), None).unwrap();
    assert_eq!(hub.exemptions_of(me), [(one, "speed"), (two, "health")]);
    assert!(!hub.end_exemption(two, "b"));
    let mut known = BTreeSet::new();
    let later = Instant::now() + Duration::from_secs(6);
    hub.guard_upkeep(&mut known, later);
    assert!(!hub.exemption_active(one) && hub.exemption_active(two));
    hub.world(|world| world.remove(id));
    hub.guard_upkeep(&mut known, later);
    assert!(!hub.exemption_active(two));
    assert_eq!(hub.exempt((me, What::Speed), None, None), Err("gone"));
}

#[test]
fn an_exemption_longer_than_the_clock_counts_lasts_until_it_ends() {
    let (server, id, _) = playing();
    let hub = &server.shared;
    let me = id.get();
    // `anticheat exempt <player> <what> 18446744073709551615`: no end the clock can name.
    let endless = Some(Duration::from_secs(u64::MAX));
    let one = hub.exempt((me, What::Speed), None, endless).unwrap();
    let mut known = BTreeSet::new();
    hub.guard_upkeep(&mut known, Instant::now() + Duration::from_secs(6));
    assert!(hub.exemption_active(one));
}

#[test]
fn a_test_session_is_one_only_on_the_server_its_ticket_names() {
    let (server, ..) = playing();
    let hub = &server.shared;
    let ours = "0b8b1c5e-3a51-4c3a-9c55-3f1f0a9d7e21";
    let tests = &hub.accounts.get().unwrap().names.tests;
    tests.signed_in(ACCOUNT, Some(ours.to_owned()));
    assert!(!hub.test_session(Some(ACCOUNT)), "a server with no id yet");
    hub.set_portal_id(Some(ours.to_owned()));
    assert!(hub.test_session(Some(ACCOUNT)));
    assert!(!hub.test_session(Some("another")) && !hub.test_session(None));
    tests.signed_in(ACCOUNT, Some("another-server".to_owned()));
    assert!(!hub.test_session(Some(ACCOUNT)));
}

#[test]
fn the_guard_is_shared_with_its_thread_and_stops_with_the_server() {
    let (server, ..) = playing();
    let guard = Arc::clone(&server.shared.guard);
    guard.feed.open();
    drop(server);
    assert!(!guard.feed.is_open());
}

#[test]
fn what_a_rule_of_the_server_finds_is_recorded_and_raises_no_flag() {
    use crate::world::checks::Finding;
    let (server, id, profile) = playing();
    let hub = &server.shared;
    set(hub, "anticheat_mode", "live");
    hub.guard.feed.open();
    let mut decisions = Decisions::default();
    decisions.findings.push(Finding {
        player: id,
        rule: crate::world::fights::bounds::SHOT_CHECK,
        refused: true,
        detail: "a shot".into(),
        unsaid: 2,
    });
    hub.dispatch(decisions);
    let told = told(hub);
    assert!(matches!(
        told[..],
        [(
            _,
            Fact::Found {
                refused: true,
                count: 3,
                ..
            }
        )]
    ));
    let kept = hub.flag_store().signals(profile);
    let signal = Signal::decode(&kept[0].record).unwrap();
    assert_eq!(
        (signal.source, signal.category, signal.level, signal.count),
        (Source::ServerRule, Category::Combat, Level::Note, 3)
    );
    assert!(signal.prevented);
    assert!(hub.flags_of(Who::Account(profile)).is_empty());
}

#[test]
fn held_and_fastened_vehicles_follow_who_rides_in_them_and_who_simulates_them() {
    let (server, id, _) = playing();
    let hub = &server.shared;
    let me = id.get();
    let body = romevi_session::entity::Body::at([0.0; 3], 0.0);
    let car = hub.create_vehicle("test", 0x1234, &body).unwrap();
    hub.guard.feed.open();
    // What goes on for the player because of vehicles: none at all, or its effects.
    let mut now = 0;
    let mut effects = |hub: &Hub| {
        hub.observe_held();
        // Something is always told, so that the feed never has to be waited for.
        hub.observe(0, &Fact::Note { body: Vec::new() });
        for (player, fact) in told(hub) {
            if let Fact::Holding { effects, on, .. } = fact {
                assert_eq!(player, me);
                now = if on { effects } else { 0 };
            }
        }
        now
    };
    hub.set_vehicle_frozen(car, true).unwrap();
    assert_eq!(effects(hub), 0, "nobody is in it");
    let seat = |rider: Option<PlayerId>| {
        hub.world(|world| {
            let car = world.entities.get_mut(car).unwrap();
            car.seats = rider.map(|rider| (0, rider)).into_iter().collect();
        });
    };
    seat(Some(id));
    assert_eq!(effects(hub), effect::VEHICLE | effect::FROZEN);
    hub.set_vehicle_fireproof(car, true).unwrap();
    let both = effect::VEHICLE | effect::FROZEN | effect::INVINCIBLE;
    assert_eq!(effects(hub), both);
    seat(None);
    assert_eq!(effects(hub), 0);
    hub.world(|world| world.entities.hand(car, Some(id)));
    assert_eq!(effects(hub), both, "their game simulates it");
    hub.set_vehicle_frozen(car, false).unwrap();
    hub.set_vehicle_fireproof(car, false).unwrap();
    assert_eq!(effects(hub), 0);
}

#[test]
fn a_car_that_drives_faster_is_told_while_it_does_and_while_it_rolls_on() {
    let (server, id, _) = playing();
    let hub = &server.shared;
    let body = romevi_session::entity::Body::at([0.0; 3], 0.0);
    let car = hub.create_vehicle("test", 0x1234, &body).unwrap();
    hub.world(|world| world.entities.hand(car, Some(id)));
    hub.guard.feed.open();
    let faster = romevi_session::handling::Handling {
        power: 50,
        ..Default::default()
    };
    hub.set_vehicle_handling(car, faster).unwrap();
    let effects = effect::VEHICLE | effect::VELOCITY;
    let facts = told(hub);
    assert!(
        matches!(facts[..], [(player, Fact::Holding { effects: told, on: true, .. })]
            if player == id.get() && told == effects),
        "{facts:?}"
    );
    hub.set_vehicle_handling(car, Default::default()).unwrap();
    let facts: Vec<Fact> = told(hub).into_iter().map(|(_, fact)| fact).collect();
    assert!(matches!(facts[0], Fact::Holding { on: false, .. }));
    assert_eq!(facts[1..], [orders::expected(effects, None)]);
}

#[test]
fn the_anti_cheat_s_questions_go_out_no_faster_than_they_may() {
    let (server, id, _) = playing();
    let hub = &server.shared;
    let connection = hub.world(|world| world.seats[&id].connection);
    let (send, sent) = crate::resources::push_queue::channel();
    hub.streams.lock().unwrap().insert(id, (connection, send));
    for _ in 0..10 {
        hub.guard_ask(id.get(), connection as u32, &[1, 2]);
    }
    let most = romevi_session::guard::MAX_NOTES_PER_SECOND;
    let passed = sent.try_iter().count();
    // A second may go by while they are asked.
    assert!((most..=2 * most).contains(&passed), "{passed}");
}
