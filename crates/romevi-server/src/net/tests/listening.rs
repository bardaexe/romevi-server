// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's push stream over QUIC, written by its connection's lane.
use super::quic::{WAIT, enter, serve};
use super::*;

#[test]
fn a_listening_game_needs_no_thread_and_hears_everything_in_order() {
    use romevi_session::packet::ToClient;
    use romevi_session::{Order, Pushed, order::Armour};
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
                    let mut decisions = crate::world::decisions::Decisions::default();
                    let amount = step * 4 + thread;
                    decisions.order([id], &Order::Armour(Armour { amount }));
                    shared.dispatch(decisions);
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
