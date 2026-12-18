// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Datagrams beside QUIC on an endpoint's socket: a STUN question answered by a test STUN
//! server, knocks, and QUIC still working on the same socket.

mod common;

use std::{
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

use common::{echo_server, loopback};
use romevi_quic::{Config, Endpoint, Trust, stun};

/// The longest anything here may take on loopback: a bound, never a wait.
const WITHIN: Duration = Duration::from_secs(5);

/// A STUN server on 127.0.0.1 answering `answers` Binding requests with the sender's address.
fn stun_server(answers: usize) -> SocketAddr {
    let socket = UdpSocket::bind(loopback()).unwrap();
    let address = socket.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 1500];
        let mut answered = 0;
        while answered < answers {
            let Ok((read, from)) = socket.recv_from(&mut buffer) else {
                return;
            };
            if let Some(transaction) = stun::requested(&buffer[..read]) {
                let _ = socket.send_to(&stun::answer(&transaction, from), from);
                answered += 1;
            }
        }
    });
    address
}

#[test]
fn a_stun_server_names_the_socket_quic_then_connects_from() {
    let (_server, identity, address) = echo_server(Config::server());
    let client = Endpoint::client(loopback(), Config::game()).unwrap();
    let stun = stun_server(1);
    // On loopback no router stands between: the outside address is the socket's own.
    let outside = client.outside(&[stun], Instant::now() + WITHIN).unwrap();
    assert_eq!(outside, client.local_addr().unwrap());
    // QUIC on the same socket is untouched.
    let connection = client
        .connect(address, Trust::Key(identity.fingerprint()))
        .unwrap();
    let stream = connection.open_bi(Some(Instant::now() + WITHIN)).unwrap();
    stream
        .write_all(b"hi", Some(Instant::now() + WITHIN))
        .unwrap();
}

#[test]
fn a_stun_server_of_the_other_family_is_not_asked() {
    let client = Endpoint::client(loopback(), Config::game()).unwrap();
    let ipv6: SocketAddr = "[::1]:3478".parse().unwrap();
    let error = client
        .outside(&[ipv6], Instant::now() + WITHIN)
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
}

#[test]
fn knocks_are_dropped_and_other_datagrams_beside_quic_are_kept_for_reading() {
    let (server, identity, address) = echo_server(Config::server());
    let peer = UdpSocket::bind(loopback()).unwrap();
    let client = Endpoint::client(loopback(), Config::game()).unwrap();
    client.knock(address).unwrap();
    // Not QUIC: refused before it is sent.
    assert!(client.send_beside(address, &[0x40, 1, 2]).is_err());
    peer.send_to(b"\x05something else", address).unwrap();
    let (from, datagram) = server.recv_beside(Some(Instant::now() + WITHIN)).unwrap();
    assert_eq!(from, peer.local_addr().unwrap());
    assert_eq!(datagram, b"\x05something else");
    // The knock was dropped, not kept, and QUIC still answers on the socket knocked on.
    assert!(
        server
            .recv_beside(Some(Instant::now() + Duration::from_millis(1)))
            .is_err()
    );
    client
        .connect(address, Trust::Key(identity.fingerprint()))
        .unwrap();
}
