// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A game's second try: a client on a plain UDP socket and a server on its usual one, over
//! real UDP on 127.0.0.1.

#![cfg(feature = "server")]

mod common;

use std::time::{Duration, Instant};

use common::*;
use romevi_quic::{Config, Endpoint, Trust};

/// Deadlines of steps whose timing is not what the test is about: generous, so a machine busy
/// with other builds does not fail them.
const SLACK: Duration = Duration::from_secs(30);
/// Bytes sent through the stream: far more than one packet, so QUIC fills many.
const STREAM_BYTES: usize = 200_000;

#[test]
fn a_plain_client_connects_and_carries_a_stream_and_datagrams() {
    let (_server, identity, address) = echo_server(Config::server());
    let mut config = Config::game();
    config.connect_timeout = SLACK;
    let client = Endpoint::client_plain_for(address, config).expect("client");
    assert_eq!(client.heard(), 0);
    let connection = client
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    assert!(client.heard() > 0, "the server's answers were counted");

    let data = pattern(STREAM_BYTES);
    assert_eq!(echo_through(&connection, &data, SLACK), data);

    connection.send_datagram(b"plain").expect("datagram");
    let (_, back) = client
        .recv_datagram(Some(Instant::now() + SLACK))
        .expect("echoed datagram");
    assert_eq!(&back[..], b"plain");
}
