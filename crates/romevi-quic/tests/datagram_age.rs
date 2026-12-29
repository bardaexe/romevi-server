// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How old a server's views are when they arrive, on lines that delay and lose packets: what the
//! transport itself adds to the way there.
//! `cargo test -p romevi-quic --release --test datagram_age -- --ignored --nocapture` prints it.

#![cfg(feature = "server")]

mod common;

use std::time::{Duration, Instant};

use common::*;
use romevi_quic::{Conditions, Config, Endpoint, MemoryNetwork, Trust};

const SERVER: &str = "10.0.0.1:46060";
const CLIENT: &str = "10.0.0.2:0";
/// The bytes of a view's part, and where its time and number stand in it.
const PART: usize = 1000;
const STAMP: usize = 8;
/// How long each line is measured, and how long after its last view one may still arrive.
const MEASURED: Duration = Duration::from_secs(20);
const LATEST: Duration = Duration::from_secs(5);

/// Views of `parts` full datagrams every `every` over `conditions`: the ages of the datagrams that
/// came beyond the line's own delay, in milliseconds and in order, and how many were sent.
fn ages(conditions: Conditions, every: Duration, parts: usize) -> (Vec<f64>, usize) {
    let network = MemoryNetwork::new(11);
    network.set_conditions(conditions);
    let identity = identity(1);
    let server = Endpoint::server_on(
        network.link(SERVER.parse().unwrap()),
        &identity,
        Config::server(),
    )
    .unwrap();
    let accepted = serve_echo_reporting(&server);
    let mut patient = Config::game();
    patient.connect_timeout = Duration::from_secs(20);
    let client = Endpoint::client_on(network.link(CLIENT.parse().unwrap()), patient).unwrap();
    let connection = client
        .connect(SERVER.parse().unwrap(), Trust::Key(identity.fingerprint()))
        .expect("connect");
    let to_client = accepted.recv_timeout(LATEST).expect("accepted");
    let start = Instant::now();
    let sender = std::thread::spawn(move || {
        let (mut sent, mut next) = (0, start);
        while start.elapsed() < MEASURED {
            std::thread::sleep(next.saturating_duration_since(Instant::now()));
            next += every;
            for _ in 0..parts {
                let mut view = vec![0u8; PART];
                let at = start.elapsed().as_nanos() as u64;
                view[..STAMP].copy_from_slice(&at.to_le_bytes());
                sent += usize::from(to_client.send_datagram(&view).is_ok());
            }
        }
        sent
    });
    let mut ages = Vec::new();
    let until = start + MEASURED + Duration::from_secs(1);
    while let Ok(view) = connection.recv_datagram(Some(until)) {
        let at = u64::from_le_bytes(view[..STAMP].try_into().unwrap());
        let age = start.elapsed().saturating_sub(Duration::from_nanos(at));
        ages.push((age.as_secs_f64() - conditions.delay.as_secs_f64()) * 1000.0);
    }
    ages.sort_by(f64::total_cmp);
    (ages, sender.join().unwrap())
}

#[test]
#[ignore = "takes minutes and prints a table; run by hand"]
fn the_age_of_views_on_lossy_lines() {
    println!(
        "line               view        | arrived | later than the line: middle   95 %   99 %"
    );
    for (delay, loss) in [(15, 0.0), (15, 0.02), (70, 0.01), (70, 0.03), (70, 0.08)] {
        for (every, parts) in [(50, 1), (50, 3), (25, 2)] {
            let conditions = Conditions {
                delay: Duration::from_millis(delay),
                loss,
                ..Conditions::default()
            };
            let (ages, sent) = ages(conditions, Duration::from_millis(every), parts);
            let at = |percent: usize| ages[(ages.len() - 1) * percent / 100];
            println!(
                "{delay:>3} ms, {:>2.0} % lost  {:>3} KB/s    | {:>5.1} % | {:>27.1} {:>6.1} {:>6.1}",
                loss * 100.0,
                parts as u64 * 1000 / every,
                ages.len() as f64 * 100.0 / sent as f64,
                at(50),
                at(95),
                at(99),
            );
        }
    }
}
