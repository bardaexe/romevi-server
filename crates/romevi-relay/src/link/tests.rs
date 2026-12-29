// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The link's handshake over loopback: a relay's link endpoint and a game server's endpoint.

use super::*;
use crate::secret::nonce;
use romevi_quic::{
    Endpoint, Identity, Trust,
    tunnel::{Frame, Keys, Kind, open, seal},
};
use std::{
    net::SocketAddr,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// The longest anything here may take: a bound, never a wait.
const WITHIN: Duration = Duration::from_secs(10);
const PLAYERS_PORT: u16 = 46060;

fn loopback() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

/// A relay's link endpoint for `secret`; each handshake's outcome comes out of the channel.
fn relay(secret: &Secret) -> (Endpoint, mpsc::Receiver<Result<Accepted, Refusal>>) {
    let endpoint = Endpoint::server(loopback(), &secret.identity(), relay_config()).unwrap();
    let (sender, outcomes) = mpsc::channel();
    let accepting = endpoint.clone();
    let secret = secret.clone();
    thread::spawn(move || {
        while let Ok(connection) = accepting.accept(None) {
            let sender = sender.clone();
            let secret = secret.clone();
            thread::spawn(move || {
                if let Ok(outcome) = accept(&connection, &secret, PLAYERS_PORT, None) {
                    let _ = sender.send(outcome);
                }
                // Keep the link open until the test ends.
                connection.wait_closed(Some(Instant::now() + WITHIN));
            });
        }
    });
    (endpoint, outcomes)
}

fn game_server() -> Endpoint {
    let seed = [5u8; 32];
    let identity = Identity::from_seed(&seed).unwrap();
    Endpoint::server(loopback(), &identity, romevi_quic::Config::server()).unwrap()
}

/// Whether `from`'s keys open what `to`'s seal, both ways.
fn same_keys(server: &Keys, relay: &Keys) -> bool {
    let crosses = |sealer: &romevi_quic::tunnel::Key, opener: &romevi_quic::tunnel::Key| {
        let mut sealed = Vec::new();
        let frame = Frame {
            kind: Kind::Ping,
            verified: false,
            player: None,
            payload: &[1; 8],
        };
        seal(sealer, 1, &frame, &mut sealed);
        open(opener, &mut sealed).is_ok()
    };
    crosses(&relay.to_server, &server.to_server) && crosses(&server.to_players, &relay.to_players)
}

#[test]
fn the_right_secret_links_with_the_same_keys_on_both_sides() {
    let secret = Secret::generate();
    let (relay, outcomes) = relay(&secret);
    let server = game_server();
    let dialled = dial(&server, relay.local_addr().unwrap(), &secret).unwrap();
    assert_eq!(dialled.players_port, PLAYERS_PORT);
    assert_eq!(dialled.public, None);
    let accepted = outcomes.recv_timeout(WITHIN).unwrap().unwrap();
    assert_eq!(accepted.server, server.local_addr().unwrap());
    assert!(same_keys(&dialled.keys, &accepted.keys));
    // The relay's STATS arrive on the server's lines.
    accepted
        .lines
        .send(&Line::Stats(Stats::default()), None)
        .unwrap();
    let mut lines = dialled.lines;
    assert_eq!(
        lines.next(Some(Instant::now() + WITHIN)).unwrap(),
        Line::Stats(Stats::default())
    );
}

#[test]
fn another_secret_fails_as_identity_and_the_relay_hears_no_link() {
    let (relay, outcomes) = relay(&Secret::generate());
    let server = game_server();
    let error = dial(&server, relay.local_addr().unwrap(), &Secret::generate())
        .err()
        .unwrap();
    assert!(matches!(error, DialError::Identity), "{error:?}");
    assert!(error.to_string().contains("relay_secret"));
    assert!(outcomes.try_recv().is_err());
}

/// A handshake by hand from a client that accepts any key: what the relay says to `proof`.
fn handshake_by_hand(
    relay: SocketAddr,
    server_nonce: [u8; NONCE_BYTES],
    proof: impl FnOnce([u8; NONCE_BYTES]) -> [u8; PROOF_BYTES],
) -> Line {
    let client = game_server();
    let deadline = Some(Instant::now() + WITHIN);
    let connection = client.connect_as(relay, Trust::Loopback, ALPN).unwrap();
    let mut lines = Lines::new(connection.open_bi(deadline).unwrap());
    lines
        .send(
            &Line::Link {
                version: VERSION,
                nonce: server_nonce,
            },
            deadline,
        )
        .unwrap();
    let Line::Relay { nonce, .. } = lines.next(deadline).unwrap() else {
        panic!("no RELAY");
    };
    lines.send(&Line::Proof(proof(nonce)), deadline).unwrap();
    lines.next(deadline).unwrap()
}

#[test]
fn a_bad_proof_is_refused() {
    let secret = Secret::generate();
    let (relay, outcomes) = relay(&secret);
    let answer = handshake_by_hand(relay.local_addr().unwrap(), nonce(), |_| [0; PROOF_BYTES]);
    assert_eq!(answer, Line::Refused(Refusal::Secret));
    assert!(matches!(
        outcomes.recv_timeout(WITHIN).unwrap(),
        Err(Refusal::Secret)
    ));
}

#[test]
fn a_recorded_proof_is_refused_on_a_new_link() {
    let secret = Secret::generate();
    let (relay, outcomes) = relay(&secret);
    let address = relay.local_addr().unwrap();
    let server_nonce = nonce();
    let mut recorded = [0u8; PROOF_BYTES];
    let first = handshake_by_hand(address, server_nonce, |relay_nonce| {
        recorded = proof(&secret, &server_nonce, &relay_nonce);
        recorded
    });
    assert_eq!(first, Line::Linked);
    assert!(outcomes.recv_timeout(WITHIN).unwrap().is_ok());
    let replayed = handshake_by_hand(address, server_nonce, |_| recorded);
    assert_eq!(replayed, Line::Refused(Refusal::Secret));
}

#[test]
fn one_address_leaves_places_for_the_game_server() {
    let limits = relay_config().limits;
    // A server that links again holds its old link until that one timed out.
    assert!(limits.connections_per_ip >= 2);
    assert!(limits.connections_per_ip * 2 <= limits.max_connections);
}

#[test]
fn another_version_is_refused_with_its_reason() {
    let secret = Secret::generate();
    let (relay, _outcomes) = relay(&secret);
    let client = game_server();
    let deadline = Some(Instant::now() + WITHIN);
    let connection = client
        .connect_as(
            relay.local_addr().unwrap(),
            Trust::Key(secret.fingerprint()),
            ALPN,
        )
        .unwrap();
    let mut lines = Lines::new(connection.open_bi(deadline).unwrap());
    lines
        .send(
            &Line::Link {
                version: VERSION + 1,
                nonce: nonce(),
            },
            deadline,
        )
        .unwrap();
    assert_eq!(
        lines.next(deadline).unwrap(),
        Line::Refused(Refusal::Version)
    );
}
