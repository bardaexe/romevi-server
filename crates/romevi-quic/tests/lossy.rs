// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The in-memory network: loss, reordering, duplication and delay, repeatable by seed.

#![cfg(feature = "server")]

mod common;

use std::{
    collections::HashSet,
    net::SocketAddr,
    time::{Duration, Instant},
};

use common::*;
use romevi_quic::{Conditions, Config, Endpoint, MemoryNetwork, Reason, Trust};

const SERVER: &str = "10.0.0.1:46060";
const CLIENT: &str = "10.0.0.2:0";

/// Generous clocks: these tests are about integrity under loss, not about timing.
fn patient(mut config: Config) -> Config {
    config.connect_timeout = Duration::from_secs(20);
    config.idle_timeout = Duration::from_secs(30);
    config
}

fn network(
    seed: u64,
    conditions: Conditions,
) -> (MemoryNetwork, Endpoint, Endpoint, romevi_quic::Fingerprint) {
    let network = MemoryNetwork::new(seed);
    network.set_conditions(conditions);
    let identity = identity(1);
    let server = Endpoint::server_on(
        network.link(SERVER.parse().unwrap()),
        &identity,
        patient(Config::server()),
    )
    .unwrap();
    serve_echo(&server);
    let client = Endpoint::client_on(
        network.link(CLIENT.parse().unwrap()),
        patient(Config::game()),
    )
    .unwrap();
    (network, server, client, identity.fingerprint())
}

fn bad(loss: f64) -> Conditions {
    Conditions {
        loss,
        duplicate: 0.05,
        reorder: 0.2,
        delay: Duration::from_millis(200),
        jitter: Duration::from_millis(60),
        ..Conditions::default()
    }
}

fn streams_survive(seed: u64, loss: f64, size: usize) {
    let (network, _server, client, key) = network(seed, bad(loss));
    let connection = client
        .connect(SERVER.parse().unwrap(), Trust::Key(key))
        .expect("connect");
    let data = pattern(size);
    let echoed = echo_through(&connection, &data, Duration::from_secs(120));
    assert!(echoed == data, "the stream came back changed");
    let traffic = network.traffic();
    assert!(traffic.dropped > 0 && traffic.duplicated > 0, "{traffic:?}");
}

#[test]
fn streams_stay_intact_at_5_percent_loss() {
    streams_survive(5, 0.05, 300_000);
}

#[test]
fn streams_stay_intact_at_20_percent_loss() {
    streams_survive(20, 0.20, 100_000);
}

#[test]
fn datagrams_arrive_at_most_once() {
    let conditions = Conditions {
        loss: 0.1,
        duplicate: 0.3,
        reorder: 0.3,
        delay: Duration::from_millis(30),
        jitter: Duration::from_millis(40),
        ..Conditions::default()
    };
    let (network, _server, client, key) = network(7, conditions);
    let connection = client
        .connect(SERVER.parse().unwrap(), Trust::Key(key))
        .expect("connect");
    // The server is serving this connection before the count starts: a loaded machine may take a
    // while to start its threads, and datagrams sent before that are dropped, as they may be.
    assert_eq!(
        echo_through(&connection, b"up", Duration::from_secs(30)),
        b"up"
    );
    let mut seen = HashSet::new();
    for number in 0u32..300 {
        connection.send_datagram(&number.to_le_bytes()).unwrap();
        let tick = Instant::now() + Duration::from_millis(5);
        while let Ok(echo) = connection.recv_datagram(Some(tick)) {
            let got = u32::from_le_bytes(echo[..4].try_into().unwrap());
            assert!(seen.insert(got), "datagram {got} arrived twice");
        }
    }
    // The rest, until a second passes with none (at most 30 seconds on a loaded machine).
    let last = Instant::now() + Duration::from_secs(30);
    while let Ok(echo) =
        connection.recv_datagram(Some((Instant::now() + Duration::from_secs(1)).min(last)))
    {
        let got = u32::from_le_bytes(echo[..4].try_into().unwrap());
        assert!(seen.insert(got), "datagram {got} arrived twice");
    }
    assert!(network.traffic().duplicated > 0);
    // Some were lost both ways, most came back.
    assert!(
        seen.len() > 150 && seen.len() < 300,
        "{} echoes",
        seen.len()
    );
}

#[test]
fn a_sync_part_fits_at_the_minimum_mtu() {
    let conditions = Conditions {
        mtu: 1200,
        ..Conditions::default()
    };
    let (_network, _server, client, key) = network(1, conditions);
    let connection = client
        .connect(SERVER.parse().unwrap(), Trust::Key(key))
        .expect("connect");
    // Let path MTU discovery try (and fail) to go higher.
    std::thread::sleep(Duration::from_millis(1500));
    let max = connection.max_datagram_size().expect("datagrams");
    assert!(max >= 8 + 1000, "max datagram {max}");
    let part = vec![9u8; 1008];
    connection.send_datagram(&part).unwrap();
    let echo = connection
        .recv_datagram(Some(Instant::now() + Duration::from_secs(2)))
        .expect("echo");
    assert_eq!(&echo[..], &part[..]);
}

#[test]
fn loopback_trust_sends_nothing_to_another_address() {
    let (network, _server, client, _key) = network(1, Conditions::default());
    let error = client
        .connect(SERVER.parse().unwrap(), Trust::Loopback)
        .expect_err("not loopback");
    assert_eq!(error, Reason::NotLoopback);
    assert_eq!(network.traffic().sent, 0);
}

#[test]
fn migration_under_delay_keeps_the_connection() {
    let conditions = Conditions {
        delay: Duration::from_millis(40),
        ..Conditions::default()
    };
    let (_network, server, client, key) = network(3, conditions);
    let connection = client
        .connect(SERVER.parse().unwrap(), Trust::Key(key))
        .expect("connect");
    let data = pattern(50_000);
    assert_eq!(
        echo_through(&connection, &data, Duration::from_secs(10)),
        data
    );
    let before: SocketAddr = client.local_addr().unwrap();
    client.rebind().unwrap();
    assert_ne!(client.local_addr().unwrap(), before);
    assert_eq!(
        echo_through(&connection, &data, Duration::from_secs(10)),
        data
    );
    assert_eq!(connection.closed(), None);
    assert_eq!(server.connections(), 1);
}
