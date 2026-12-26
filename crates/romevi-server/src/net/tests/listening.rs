// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's push stream over QUIC, written by its connection's lane.
use super::quic::{WAIT, enter, serve};
use super::*;
use crate::world::decisions::Decisions;
use romevi_link::{Connection, Listener};
use romevi_session::{Order, Pushed, order::Armour, packet::ToClient};

/// The push stream of `game`, the only one on `server`, once the server writes it.
fn listen(server: &Server, game: &Connection) -> Listener {
    let listener = game.listen().unwrap();
    let until = Instant::now() + WAIT;
    let streams = || server.shared.streams.lock().unwrap().len();
    while streams() == 0 {
        assert!(Instant::now() < until, "the stream is not known");
        thread::yield_now();
    }
    listener
}

/// The first order on `listener` that `wanted` takes something from.
fn heard<T>(listener: &Listener, wanted: impl Fn(&Order) -> Option<T>) -> T {
    let until = Instant::now() + WAIT;
    while let Some(Pushed::Packets(packets)) = listener.wait(WAIT) {
        let mut orders = packets.iter().filter_map(|packet| match packet {
            ToClient::Order(order) => Some(order),
            _ => None,
        });
        if let Some(found) = orders.find_map(&wanted) {
            return found;
        }
        assert!(Instant::now() < until, "the order did not come");
    }
    panic!("the stream ended or told nothing");
}

/// One armour order to `player`.
fn armour(player: PlayerId, amount: i64) -> Decisions {
    let mut decisions = Decisions::default();
    decisions.order([player], &Order::Armour(Armour { amount }));
    decisions
}

#[test]
fn a_listening_game_hears_its_item_rules_as_they_change_and_on_a_new_stream() {
    // One of the game's own: the world takes no other.
    let item = romevi_natives::joaat("vehiclemod_rim_donk_001");
    let server = serve(4);
    let game = enter(&server, "player", 0.0);
    let set = |open| {
        let id = game.player_id;
        let rule = |world: &mut Lobby| world.set_unlock("shop", id, item, Some(open));
        assert!(server.shared.decide(rule).is_ok());
    };
    let rules = |order: &Order| match order {
        Order::Unlocks(rules) => Some((rules.on.clone(), rules.off.clone())),
        _ => None,
    };
    let listener = listen(&server, &game);
    set(true);
    assert_eq!(heard(&listener, rules), (vec![item], vec![]));
    set(false);
    assert_eq!(heard(&listener, rules), (vec![], vec![item]));
    // A stream opened anew starts with what holds.
    drop(listener);
    let listener = game.listen().unwrap();
    assert_eq!(heard(&listener, rules), (vec![], vec![item]));
}

#[test]
fn a_turn_of_syncs_looks_after_the_street_events() {
    let server = serve(4);
    let mut game = enter(&server, "player", 0.0);
    let listener = listen(&server, &game);
    let shared = &server.shared;
    let mut convars = shared.convars.write().unwrap();
    convars.insert("world_events".into(), "on".into());
    drop(convars);
    let connection = shared.world(|world| world.seats[&game.player_id].connection);
    let member = Requester {
        id: game.player_id,
        connection,
    };
    shared.world(|world| {
        // As if none was looked at before, so that the next sync's round is due.
        world.world_events = Default::default();
        world.event_support(&member, true);
    });
    let here = romevi_session::Transform::new([0.0; 3], 0.0).ok();
    game.synchronize_waiting(0, 2, here, &[], WAIT).unwrap();
    heard(&listener, |order| {
        matches!(order, Order::WorldEvents(_)).then_some(())
    });
}

#[test]
fn what_is_decided_in_turn_waits_for_the_syncs_before_it() {
    let server = serve(4);
    let game = enter(&server, "player", 0.0);
    let listener = listen(&server, &game);
    let (shared, id) = (&server.shared, game.player_id);
    // A lane decided something and did not carry it out yet.
    let before = shared.world(|_| shared.turnstile.ticket());
    let (said, ruled) = std::sync::mpsc::channel();
    thread::scope(|scope| {
        scope.spawn(move || {
            shared.in_turn(|_| {
                said.send(()).unwrap();
                ((), armour(id, 2))
            });
        });
        ruled.recv().unwrap();
        // The other's ticket is taken once the world's lock is free again.
        shared.world(|_| ());
        before.wait();
        shared.dispatch(armour(id, 1));
        drop(before);
    });
    let amount = |order: &Order| match order {
        Order::Armour(Armour { amount }) => Some(*amount),
        _ => None,
    };
    assert_eq!(heard(&listener, amount), 1);
    // What decided nothing takes no place in the order.
    let (_waiting, value) = (
        shared.turnstile.ticket(),
        shared.in_turn(|_| (7, Decisions::default())),
    );
    assert_eq!(value, 7);
}

#[test]
fn a_listening_game_needs_no_thread_and_hears_everything_in_order() {
    let server = serve(4);
    let game = enter(&server, "player", 0.0);
    let listener = game.listen().unwrap();
    let threads = || server.shared.stream_workers.load(Ordering::Acquire);
    let until = Instant::now() + WAIT;
    // Only the control stream's is left: the one that read `LISTEN` ended.
    while threads() != 1 {
        assert!(Instant::now() < until, "{} threads", threads());
        thread::yield_now();
    }
    // Ordered by four threads at once, a fourth of the numbers each: every fourth in order.
    const EACH: i64 = 250;
    thread::scope(|scope| {
        for thread in 0..4 {
            let (shared, id) = (&server.shared, game.player_id);
            scope.spawn(move || {
                for step in 0..EACH {
                    shared.dispatch(armour(id, step * 4 + thread));
                }
            });
        }
    });
    let mut next = [0i64, 1, 2, 3];
    let mut heard = 0;
    while heard < 4 * EACH {
        let Some(Pushed::Packets(packets)) = listener.wait(WAIT) else {
            panic!("the stream ended after {heard}");
        };
        for packet in packets {
            if let ToClient::Order(Order::Armour(Armour { amount })) = packet {
                let thread = (amount % 4) as usize;
                assert_eq!(amount, next[thread], "in order, none missing");
                next[thread] += 4;
                heard += 1;
            }
        }
    }
    // Its seat ends: so does the stream, and the server keeps nothing of it.
    server.shared.world(|world| world.remove(game.player_id));
    while server
        .shared
        .streams
        .lock()
        .unwrap()
        .contains_key(&game.player_id)
    {
        assert!(Instant::now() < until + 2 * WAIT, "the stream is kept");
        thread::sleep(Duration::from_millis(5));
    }
}
