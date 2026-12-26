// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A server that takes its connections and their streams from one queue
//! (`Endpoint::arrival`), on the in-memory network.

mod common;

use std::{
    collections::HashMap,
    net::SocketAddr,
    time::{Duration, Instant},
};

use common::identity;
use romevi_quic::{Arrival, Config, Endpoint, MemoryNetwork, Reason, Trust};

/// The longest anything here may take: a bound, never a wait.
const WITHIN: Duration = Duration::from_secs(10);

const SERVER: &str = "192.168.1.10:46060";

fn address(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

fn player(network: &MemoryNetwork, at: &str) -> Endpoint {
    Endpoint::client_on(network.link(address(at)), Config::game()).unwrap()
}

/// The next arrival, at most [`WITHIN`] away.
fn next(server: &Endpoint) -> Arrival {
    server
        .arrival(Some(Instant::now() + WITHIN))
        .expect("an arrival")
}

#[test]
fn connections_their_streams_and_their_ends_arrive_on_one_queue() {
    let network = MemoryNetwork::new(21);
    let server = Endpoint::server_on(
        network.link(address(SERVER)),
        &identity(1),
        Config::server(),
    )
    .unwrap();
    let trust = Trust::Key(identity(1).fingerprint());
    let (first, second) = (
        player(&network, "203.0.113.30:51000"),
        player(&network, "203.0.113.31:51000"),
    );
    let first_connection = first.connect(address(SERVER), trust).unwrap();
    let second_connection = second.connect(address(SERVER), trust).unwrap();
    // A stream reaches the server with its first byte: each says whose it is.
    let mut opened = Vec::new();
    for (connection, byte) in [
        (&first_connection, b'a'),
        (&second_connection, b'b'),
        (&first_connection, b'a'),
    ] {
        let stream = connection.open_bi(Some(Instant::now() + WITHIN)).unwrap();
        stream
            .write_all(&[byte], Some(Instant::now() + WITHIN))
            .unwrap();
        opened.push(stream);
    }
    let mut connected = HashMap::new();
    let mut streams: HashMap<u64, Vec<u8>> = HashMap::new();
    while connected.len() < 2 || streams.values().map(Vec::len).sum::<usize>() < 3 {
        match next(&server) {
            Arrival::Connected(connection) => {
                connected.insert(connection.id(), connection);
            }
            Arrival::Stream(connection, stream) => {
                let mut byte = [0];
                stream
                    .read(&mut byte, Some(Instant::now() + WITHIN))
                    .unwrap();
                streams.entry(connection.id()).or_default().push(byte[0]);
            }
            Arrival::Closed(id) => panic!("connection {id} closed"),
        }
    }
    let mut sides: Vec<Vec<u8>> = streams.values().cloned().collect();
    sides.sort();
    assert_eq!(sides, [vec![b'a', b'a'], vec![b'b']]);
    assert!(streams.keys().all(|id| connected.contains_key(id)));
    let first_id = streams
        .iter()
        .find(|(_, bytes)| bytes[0] == b'a')
        .map(|(id, _)| *id)
        .unwrap();
    first_connection.close(0, "");
    drop(opened);
    match next(&server) {
        Arrival::Closed(id) => assert_eq!(id, first_id),
        other => panic!("{other:?}"),
    }
    server.close(0, "");
    let stopped = server.arrival(Some(Instant::now() + WITHIN)).err();
    assert_eq!(
        stopped.as_ref().and_then(Reason::of),
        Some(&Reason::Stopped)
    );
}

#[test]
fn a_connection_made_before_the_first_arrival_still_arrives_with_its_stream() {
    let network = MemoryNetwork::new(22);
    let server = Endpoint::server_on(
        network.link(address(SERVER)),
        &identity(1),
        Config::server(),
    )
    .unwrap();
    let trust = Trust::Key(identity(1).fingerprint());
    let early = player(&network, "203.0.113.32:51000");
    let connection = early.connect(address(SERVER), trust).unwrap();
    let stream = connection.open_bi(Some(Instant::now() + WITHIN)).unwrap();
    stream
        .write_all(b"x", Some(Instant::now() + WITHIN))
        .unwrap();
    // Until the server has the connection, nothing can arrive yet.
    let until = Instant::now() + WITHIN;
    while server.connections() == 0 {
        assert!(
            Instant::now() < until,
            "the handshake never reached the server"
        );
        std::thread::yield_now();
    }
    let Arrival::Connected(at_server) = next(&server) else {
        panic!("the connection first");
    };
    let Arrival::Stream(on, _stream) = next(&server) else {
        panic!("then its stream");
    };
    assert_eq!(on.id(), at_server.id());
}
