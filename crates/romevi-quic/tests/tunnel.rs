// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A server behind a relay's tunnel on the in-memory network: a forwarder written here with the
//! frame codec stands in for the relay. Players keep their own address at the server, the
//! server's key is still pinned end to end, and only the relay may speak for routed addresses.

mod common;

use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use common::{echo_through, identity, pattern, serve_echo_reporting};
use romevi_quic::tunnel::{self, Frame, Key, Keys, Kind, OVERHEAD_V4};
use romevi_quic::{
    Conditions, Config, Endpoint, MemoryNetwork, MemorySocket, Reason, Trust, config,
};

/// The longest anything here may take: a bound, never a wait.
const WITHIN: Duration = Duration::from_secs(10);

const SERVER: &str = "192.168.1.10:46060";
const RELAY_PLAYERS: &str = "198.51.100.1:46060";
const RELAY_LINK: &str = "198.51.100.1:46070";

fn address(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

fn keys() -> Keys {
    Keys {
        to_server: Key::new([11; 32]),
        to_players: Key::new([22; 32]),
    }
}

/// What the forwarder saw of one frame to the players' side.
#[derive(Clone, Copy, Debug)]
struct Seen {
    verified: bool,
    inner: usize,
}

/// A relay written with the codec: players' datagrams go sealed to the server, the server's
/// frames go opened to the player they name.
struct Forwarder {
    link: MemorySocket,
    seen: Arc<Mutex<Vec<Seen>>>,
    sent: Arc<Mutex<u64>>,
}

impl Forwarder {
    fn start(network: &MemoryNetwork, server: SocketAddr) -> Self {
        let players = network.socket(address(RELAY_PLAYERS));
        let link = network.socket(address(RELAY_LINK));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sent = Arc::new(Mutex::new(0));
        let forwarder = Self { link, seen, sent };
        let (inward, link) = (players.clone(), forwarder.link.clone());
        let (counter, to_server) = (forwarder.sent.clone(), keys().to_server);
        std::thread::spawn(move || {
            while let Ok((player, datagram)) = inward.recv(None) {
                let frame = Frame {
                    kind: Kind::Packet,
                    verified: false,
                    player: Some(player),
                    payload: &datagram,
                };
                let mut sealed = Vec::new();
                let mut counter = counter.lock().unwrap();
                *counter += 1;
                tunnel::seal(&to_server, *counter, &frame, &mut sealed);
                link.send_to(server, &sealed);
            }
        });
        let (outward, link, seen) = (players, forwarder.link.clone(), forwarder.seen.clone());
        let to_players = keys().to_players;
        std::thread::spawn(move || {
            while let Ok((_, mut frame)) = link.recv(None) {
                let Ok(opened) = tunnel::open(&to_players, &mut frame) else {
                    continue;
                };
                let inner = &frame[opened.payload];
                seen.lock().unwrap().push(Seen {
                    verified: opened.verified,
                    inner: inner.len(),
                });
                if let Some(player) = opened.player {
                    outward.send_to(player, inner);
                }
            }
        });
        forwarder
    }

    /// Sends the server a frame naming `player`, from the relay's link.
    fn frame_for(&self, server: SocketAddr, player: &str, inner: &[u8]) {
        let frame = Frame {
            kind: Kind::Packet,
            verified: false,
            player: Some(address(player)),
            payload: inner,
        };
        let mut sealed = Vec::new();
        let mut counter = self.sent.lock().unwrap();
        *counter += 1;
        tunnel::seal(&keys().to_server, *counter, &frame, &mut sealed);
        self.link.send_to(server, &sealed);
    }
}

/// A server at [`SERVER`] with a tunnel open to [`RELAY_LINK`].
fn tunnelled_server(network: &MemoryNetwork, config: Config) -> (Endpoint, Forwarder) {
    let server = Endpoint::server_on(network.link(address(SERVER)), &identity(1), config).unwrap();
    server.tunnel_open(address(RELAY_LINK), keys(), false);
    let forwarder = Forwarder::start(network, address(SERVER));
    (server, forwarder)
}

fn player(network: &MemoryNetwork, at: &str) -> Endpoint {
    Endpoint::client_on(network.link(address(at)), Config::game()).unwrap()
}

/// Waits until `condition` holds, at most [`WITHIN`]: what the I/O thread does is seen soon.
fn eventually(mut condition: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + WITHIN;
    while Instant::now() < until {
        if condition() {
            return true;
        }
        std::thread::yield_now();
    }
    condition()
}

fn joins_through_the_relay(conditions: Conditions) {
    let network = MemoryNetwork::new(7);
    network.set_conditions(conditions);
    let (server, forwarder) = tunnelled_server(&network, Config::server());
    let accepted = serve_echo_reporting(&server);
    let client = player(&network, "203.0.113.5:51000");
    let trust = Trust::Key(identity(1).fingerprint());
    let connection = client.connect(address(RELAY_PLAYERS), trust).unwrap();
    assert_eq!(connection.server_key(), Some(identity(1).fingerprint()));
    let data = pattern(300_000);
    assert_eq!(echo_through(&connection, &data, WITHIN), data);
    connection.send_datagram(b"voice").unwrap();
    let echoed = connection.recv_datagram(Some(Instant::now() + WITHIN));
    if conditions.loss == 0.0 {
        assert_eq!(&echoed.unwrap()[..], b"voice");
    }
    let at_server = accepted.recv_timeout(WITHIN).unwrap();
    assert_eq!(
        at_server.remote_address(),
        Some(address("203.0.113.5:51000"))
    );
    assert_eq!(at_server.via(), Some(address(RELAY_LINK)));
    let seen = forwarder.seen.lock().unwrap().clone();
    assert!(
        !seen[0].verified,
        "the first answer comes before any handshake"
    );
    assert!(seen.iter().any(|frame| frame.verified));
    let largest = usize::from(config::MAX_UDP_PAYLOAD) - OVERHEAD_V4;
    assert!(
        seen.iter().all(|frame| frame.inner <= largest),
        "one frame per segment"
    );
}

#[test]
fn players_join_through_the_relay_with_their_own_address() {
    joins_through_the_relay(Conditions::default());
}

#[test]
fn the_tunnel_survives_loss_reordering_and_duplicates() {
    joins_through_the_relay(Conditions {
        loss: 0.03,
        duplicate: 0.05,
        reorder: 0.1,
        jitter: Duration::from_millis(5),
        ..Conditions::default()
    });
}

#[test]
fn the_limits_count_the_players_own_address() {
    let network = MemoryNetwork::new(8);
    let mut config = Config::server();
    config.limits.connections_per_ip = 1;
    let (server, _forwarder) = tunnelled_server(&network, config);
    serve_echo_reporting(&server);
    let trust = Trust::Key(identity(1).fingerprint());
    let first = player(&network, "203.0.113.5:51000");
    let _kept = first.connect(address(RELAY_PLAYERS), trust).unwrap();
    let again = player(&network, "203.0.113.5:51001");
    let refused = again.connect(address(RELAY_PLAYERS), trust).err();
    assert_eq!(refused, Some(Reason::Refused));
    let other = player(&network, "203.0.113.6:51000");
    other.connect(address(RELAY_PLAYERS), trust).unwrap();
}

#[test]
fn the_limit_per_address_can_be_lowered_while_the_server_runs() {
    let network = MemoryNetwork::new(11);
    let server = Endpoint::server_on(
        network.link(address(SERVER)),
        &identity(1),
        Config::server(),
    )
    .unwrap();
    serve_echo_reporting(&server);
    let trust = Trust::Key(identity(1).fingerprint());
    let first = player(&network, "203.0.113.7:51000");
    let _kept = first.connect(address(SERVER), trust).unwrap();
    let second = player(&network, "203.0.113.7:51001");
    let _also_kept = second.connect(address(SERVER), trust).unwrap();
    server.limit_connections_per_ip(2);
    let third = player(&network, "203.0.113.7:51002");
    assert_eq!(
        third.connect(address(SERVER), trust).err(),
        Some(Reason::Refused)
    );
    assert!(server.refused_per_address() > 0);
    let other = player(&network, "203.0.113.8:51000");
    other.connect(address(SERVER), trust).unwrap();
}

#[test]
fn the_limit_per_address_can_be_raised_past_the_default() {
    let network = MemoryNetwork::new(12);
    let server = Endpoint::server_on(
        network.link(address(SERVER)),
        &identity(1),
        Config::server(),
    )
    .unwrap();
    serve_echo_reporting(&server);
    let raised = romevi_quic::CONNECTIONS_PER_IP + 8;
    server.limit_connections_per_ip(raised);
    let trust = Trust::Key(identity(1).fingerprint());
    // Each player endpoint is kept: its connection stays open while it lives.
    let mut kept = Vec::new();
    for port in 0..raised {
        let at = format!("203.0.113.9:{}", 51000 + port);
        let one = player(&network, &at);
        kept.push((one.connect(address(SERVER), trust).unwrap(), one));
    }
    assert_eq!(server.refused_per_address(), 0);
    let past = player(&network, "203.0.113.9:52000");
    assert_eq!(
        past.connect(address(SERVER), trust).err(),
        Some(Reason::Refused)
    );
    // One attempt or more: a client may send its first packet again before the refusal.
    let refused = server.refused_per_address();
    assert!(refused > 0);
    let other = player(&network, "203.0.113.10:51000");
    other.connect(address(SERVER), trust).unwrap();
    assert_eq!(server.refused_per_address(), refused);
}

#[test]
fn a_vouched_connection_stops_counting_toward_its_address() {
    let network = MemoryNetwork::new(13);
    let mut config = Config::server();
    config.limits.connections_per_ip = 2;
    let server = Endpoint::server_on(network.link(address(SERVER)), &identity(1), config).unwrap();
    let accepted = serve_echo_reporting(&server);
    let trust = Trust::Key(identity(1).fingerprint());
    let first = player(&network, "203.0.113.11:51000");
    let first_connection = first.connect(address(SERVER), trust).unwrap();
    let second = player(&network, "203.0.113.11:51001");
    let _second = second.connect(address(SERVER), trust).unwrap();
    let third = player(&network, "203.0.113.11:51002");
    assert_eq!(
        third.connect(address(SERVER), trust).err(),
        Some(Reason::Refused)
    );
    let at_server = accepted.recv_timeout(WITHIN).unwrap();
    at_server.vouch();
    at_server.vouch();
    let _third = third.connect(address(SERVER), trust).unwrap();
    // The vouched one ends: the address still holds two counted connections.
    first_connection.close(0, "");
    at_server.wait_closed(Some(Instant::now() + WITHIN));
    let fourth = player(&network, "203.0.113.11:51003");
    assert_eq!(
        fourth.connect(address(SERVER), trust).err(),
        Some(Reason::Refused)
    );
}

/// Connects from `count` ports of `host` and keeps what connected; the first refusal ends it.
fn connect_from(
    network: &MemoryNetwork,
    host: &str,
    count: u16,
) -> Vec<(romevi_quic::Connection, Endpoint)> {
    let trust = Trust::Key(identity(1).fingerprint());
    let mut kept = Vec::new();
    for port in 0..count {
        let one = player(network, &format!("{host}:{}", 51000 + port));
        match one.connect(address(SERVER), trust) {
            Ok(connection) => kept.push((connection, one)),
            Err(reason) => {
                assert_eq!(reason, Reason::Refused);
                break;
            }
        }
    }
    kept
}

#[test]
fn a_shared_address_has_limits_of_its_own() {
    let network = MemoryNetwork::new(14);
    let mut config = Config::server();
    config.limits.connections_per_ip = 2;
    let server = Endpoint::server_on(network.link(address(SERVER)), &identity(1), config).unwrap();
    serve_echo_reporting(&server);
    let proxy = romevi_quic::Network::new("203.0.113.0".parse().unwrap(), 24).unwrap();
    server.share_addresses(vec![proxy]);
    server.limit_shared_addresses(3);
    assert_eq!(connect_from(&network, "203.0.113.20", 5).len(), 3);
    assert_eq!(
        connect_from(&network, "203.0.113.21", 5).len(),
        3,
        "each counted alone"
    );
    assert_eq!(connect_from(&network, "198.51.100.20", 5).len(), 2);
}

#[test]
fn a_local_only_server_answers_no_stranger() {
    let network = MemoryNetwork::new(9);
    let mut config = Config::server();
    config.limits.direct = romevi_quic::Direct::Local;
    let server = Endpoint::server_on(network.link(address(SERVER)), &identity(1), config).unwrap();
    serve_echo_reporting(&server);
    let trust = Trust::Key(identity(1).fingerprint());
    let mut quick = Config::game();
    quick.connect_timeout = Duration::from_millis(300);
    let stranger = Endpoint::client_on(network.link(address("203.0.113.9:5000")), quick).unwrap();
    assert_eq!(
        stranger.connect(address(SERVER), trust).err(),
        Some(Reason::TimedOut)
    );
    assert_eq!(
        network.sent_from(address(SERVER)),
        0,
        "nothing left the server"
    );
    assert!(server.tunnel_counts().strangers_dropped > 0);
    player(&network, "192.168.1.20:5000")
        .connect(address(SERVER), trust)
        .unwrap();
    server.direct_peer(address("203.0.113.50:46070"));
    player(&network, "203.0.113.50:46070")
        .connect(address(SERVER), trust)
        .unwrap();
}

#[test]
fn a_routed_address_never_arrives_directly() {
    let network = MemoryNetwork::new(10);
    let (server, forwarder) = tunnelled_server(&network, Config::server());
    let routed = "203.0.113.77:5000";
    forwarder.frame_for(address(SERVER), routed, &[0x40; 40]);
    assert!(eventually(|| server
        .tunnel_route(address(routed))
        .is_some()));
    let spoofer = network.socket(address(routed));
    spoofer.send_to(address(SERVER), &[0x40; 40]);
    assert!(eventually(|| server.tunnel_counts().routed_dropped == 1));
    assert_eq!(
        server.tunnel_route(address(routed)),
        Some(address(RELAY_LINK))
    );
}

#[test]
fn frames_naming_special_players_are_refused() {
    let network = MemoryNetwork::new(11);
    let (server, forwarder) = tunnelled_server(&network, Config::server());
    for special in ["127.0.0.1:5000", "0.0.0.0:5000", "224.0.0.1:5000"] {
        forwarder.frame_for(address(SERVER), special, &[0x40; 40]);
    }
    assert!(eventually(|| server.tunnel_counts().frames_refused == 3));
    assert_eq!(server.tunnel_route(address("127.0.0.1:5000")), None);
    // A development server's own relay may bring loopback players.
    server.tunnel_open(address(RELAY_LINK), keys(), true);
    *forwarder.sent.lock().unwrap() = 0;
    forwarder.frame_for(address(SERVER), "127.0.0.1:5000", &[0x40; 40]);
    assert!(eventually(|| server
        .tunnel_route(address("127.0.0.1:5000"))
        .is_some()));
}

#[test]
fn connect_as_offers_another_alpn() {
    let network = MemoryNetwork::new(12);
    let mut config = Config::server();
    config.alpn = b"romevi-relay/1".to_vec();
    let relay =
        Endpoint::server_on(network.link(address(RELAY_LINK)), &identity(2), config).unwrap();
    serve_echo_reporting(&relay);
    let trust = Trust::Key(identity(2).fingerprint());
    let server = player(&network, SERVER);
    server
        .connect_as(address(RELAY_LINK), trust, b"romevi-relay/1")
        .unwrap();
    assert_eq!(
        server.connect(address(RELAY_LINK), trust).err(),
        Some(Reason::Version)
    );
}
