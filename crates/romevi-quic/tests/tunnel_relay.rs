// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Both sides of a tunnel on the in-memory network: the relay's link endpoint serves it
//! (`tunnel_serve`, `tunnel_send`), the server opens it (`tunnel_open`), and pings measure it.

mod common;

use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

use common::{echo_through, identity, pattern, serve_echo_reporting};
use romevi_quic::tunnel::{Key, Keys};
use romevi_quic::{Conditions, Config, Endpoint, MemoryNetwork, Trust};

/// The longest anything here may take: a bound, never a wait.
const WITHIN: Duration = Duration::from_secs(10);
/// The ping a server sends when it links: as large as a 1200-byte IPv6 player's packet's frame.
const LINK_PING: usize = 1244;

const SERVER: &str = "192.168.1.10:46060";
const RELAY_PLAYERS: &str = "198.51.100.1:46060";
const RELAY_LINK: &str = "198.51.100.1:46070";

fn address(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

fn keys() -> Keys {
    Keys {
        to_server: Key::new([33; 32]),
        to_players: Key::new([44; 32]),
    }
}

/// The relay's two sockets: its link endpoint serves the tunnel to the server, a plain socket
/// takes players' datagrams.
fn relay(network: &MemoryNetwork) -> Endpoint {
    let link = Endpoint::server_on(
        network.link(address(RELAY_LINK)),
        &identity(2),
        Config::server(),
    )
    .unwrap();
    let players = network.socket(address(RELAY_PLAYERS));
    let outward = players.clone();
    link.tunnel_serve(address(SERVER), keys(), move |delivered| {
        outward.send_to(delivered.player, delivered.packet);
    });
    let inward = link.clone();
    std::thread::spawn(move || {
        while let Ok((player, datagram)) = players.recv(None) {
            let _ = inward.tunnel_send(player, &datagram);
        }
    });
    link
}

fn server(network: &MemoryNetwork) -> Endpoint {
    let server = Endpoint::server_on(
        network.link(address(SERVER)),
        &identity(1),
        Config::server(),
    )
    .unwrap();
    server.tunnel_open(address(RELAY_LINK), keys(), false);
    server
}

#[test]
fn a_relay_endpoint_carries_players_both_ways() {
    let network = MemoryNetwork::new(21);
    let _relay = relay(&network);
    let server = server(&network);
    let accepted = serve_echo_reporting(&server);
    let client =
        Endpoint::client_on(network.link(address("203.0.113.5:51000")), Config::game()).unwrap();
    let trust = Trust::Key(identity(1).fingerprint());
    let connection = client.connect(address(RELAY_PLAYERS), trust).unwrap();
    let data = pattern(100_000);
    assert_eq!(echo_through(&connection, &data, WITHIN), data);
    let at_server = accepted.recv_timeout(WITHIN).unwrap();
    assert_eq!(
        at_server.remote_address(),
        Some(address("203.0.113.5:51000"))
    );
    assert_eq!(at_server.via(), Some(address(RELAY_LINK)));
}

#[test]
fn a_wrong_server_key_through_the_relay_fails_as_identity() {
    let network = MemoryNetwork::new(22);
    let _relay = relay(&network);
    let server = server(&network);
    serve_echo_reporting(&server);
    let client =
        Endpoint::client_on(network.link(address("203.0.113.5:51000")), Config::game()).unwrap();
    let wrong = Trust::Key(identity(9).fingerprint());
    let refused = client.connect(address(RELAY_PLAYERS), wrong).err();
    assert_eq!(refused, Some(romevi_quic::Reason::Identity));
}

#[test]
fn pings_measure_the_path_and_fail_where_it_is_too_small() {
    let network = MemoryNetwork::new(23);
    let _relay = relay(&network);
    let server = server(&network);
    server
        .tunnel_ping(address(RELAY_LINK), LINK_PING, Instant::now() + WITHIN)
        .unwrap();
    server
        .tunnel_ping(address(RELAY_LINK), 64, Instant::now() + WITHIN)
        .unwrap();
    network.set_conditions(Conditions {
        mtu: LINK_PING - 1,
        ..Conditions::default()
    });
    let quick = Instant::now() + Duration::from_millis(200);
    assert!(
        server
            .tunnel_ping(address(RELAY_LINK), LINK_PING, quick)
            .is_err()
    );
    assert!(
        server
            .tunnel_ping(address("198.51.100.9:46070"), 64, Instant::now() + WITHIN)
            .is_err(),
        "no tunnel there"
    );
}

#[test]
fn the_relay_follows_the_server_to_a_new_address() {
    let network = MemoryNetwork::new(24);
    let relay = relay(&network);
    let moved = "192.168.1.10:46061";
    let server =
        Endpoint::server_on(network.link(address(moved)), &identity(1), Config::server()).unwrap();
    server.tunnel_open(address(RELAY_LINK), keys(), false);
    server
        .tunnel_ping(address(RELAY_LINK), 64, Instant::now() + WITHIN)
        .unwrap();
    assert_eq!(relay.tunnel_server(), Some(address(moved)));
}
