// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How even a game's syncs go while its player fires an automatic weapon over a line with a round
//! trip of 140 ms: with a loop that waits for the server's word on each shot, and with one that
//! does not. Real time, so it prints a table and is run by hand:
//! `cargo test -p romevi-server --lib net::tests::shooting -- --ignored --nocapture`
use super::*;
use romevi_link::Connection;
use romevi_quic::{Conditions, Config, MemoryNetwork, Trust};
use romevi_session::packet::ToServer;

/// The line's way, one way.
const LINE: Conditions = Conditions {
    loss: 0.0,
    duplicate: 0.0,
    reorder: 0.0,
    delay: Duration::from_millis(70),
    jitter: Duration::ZERO,
    mtu: 1452,
};
/// How long the player fires, and the time between two shots.
const FIRES: Duration = Duration::from_secs(5);
const SHOT_EVERY: Duration = Duration::from_millis(100);
/// The game's loop between two syncs.
const LOOK: Duration = Duration::from_millis(2);

/// The syncs answered a second and the longest time between two, in milliseconds.
fn fired(game: &mut Connection, spacing: Duration, waits: bool) -> (f64, u128) {
    let start = Instant::now();
    let (mut sequence, mut next, mut shot) = (10, start, start);
    let (mut syncs, mut last, mut longest) = (0u32, start, Duration::ZERO);
    game.sync_every(spacing);
    let pose = romevi_session::Transform::new([0.0; 3], 0.0).unwrap();
    while start.elapsed() < FIRES {
        let now = Instant::now();
        if now >= shot {
            shot += SHOT_EVERY;
            let packet = ToServer::Shot {
                seen: 0,
                weapon: 1,
                origin: [0.0; 3],
                direction: [1.0, 0.0, 0.0],
                hit: None,
                shooter: None,
                pull: 0,
            };
            let _ = if waits {
                game.push_every(&[packet])
            } else {
                game.tell_every(&[packet])
            };
        }
        if now >= next {
            next = now + spacing;
            sequence += 1;
            game.synchronize(0, sequence, Some(pose)).unwrap();
            syncs += 1;
            longest = longest.max(last.elapsed());
            last = Instant::now();
        }
        let _ = game.refused();
        thread::sleep(LOOK);
    }
    let rate = f64::from(syncs) / FIRES.as_secs_f64();
    (rate, longest.as_millis())
}

#[test]
#[ignore = "real time; prints a table; run by hand"]
fn a_game_that_fires_keeps_its_pace() {
    let network = MemoryNetwork::new(7);
    let address = "10.1.0.1:46060".parse().unwrap();
    let options = ServerOptions {
        listen: address,
        capacity: 4,
        key: String::new(),
    };
    let server = Server::bind_on(options, network.link(address));
    server.serve_in_background();
    println!("syncs every | waits for the word | syncs/s | longest without one, ms");
    let cases = [(50, true), (50, false), (25, true), (25, false)];
    for (port, (every, waits)) in (50000..).zip(cases) {
        network.set_conditions(Conditions::default());
        let link = network.link(([10, 1, 0, 2], port).into());
        let endpoint = romevi_quic::Endpoint::client_on(link, Config::game()).unwrap();
        let quic = endpoint
            .connect(address, Trust::Key(server.server_key()))
            .unwrap();
        let mut game = Connection::join_over(quic, &format!("p{port}"), "").unwrap();
        game.report_loaded(0).unwrap();
        network.set_conditions(LINE);
        let (rate, longest) = fired(&mut game, Duration::from_millis(every), waits);
        println!("{every:>8} ms | {waits:<18} | {rate:>7.1} | {longest:>5}");
    }
}
