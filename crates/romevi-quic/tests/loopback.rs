// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Real UDP on 127.0.0.1.

#![cfg(feature = "server")]

mod common;

use std::{
    collections::HashSet,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use common::*;
use romevi_quic::{Close, Config, Endpoint, Limits, Reason, Trust};

/// Deadlines of steps whose timing is not what a test is about: generous, so a machine busy
/// with other builds does not fail them.
const SLACK: u64 = 30;

/// A client whose `connect` waits long (the 3-second limit has its own test).
fn client() -> Endpoint {
    let mut config = Config::game();
    config.connect_timeout = Duration::from_secs(SLACK);
    Endpoint::client(loopback(), config).expect("client")
}

fn strict_client() -> Endpoint {
    Endpoint::client(loopback(), Config::game()).expect("client")
}

fn within(limit: Duration) -> Option<Instant> {
    Some(Instant::now() + limit)
}

#[test]
fn stream_echo_and_datagrams() {
    let (_server, identity, address) = echo_server(Config::server());
    let connection = client()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    assert_eq!(connection.server_key(), Some(identity.fingerprint()));

    // A sync part (8-byte header + 1000) fits even before path MTU discovery.
    let max = connection.max_datagram_size().expect("datagrams");
    assert!(max >= 8 + 1000, "max datagram {max}");

    let data = pattern(70_000);
    assert_eq!(
        echo_through(&connection, &data, Duration::from_secs(SLACK)),
        data
    );

    // 1000 datagrams, a few in flight at a time; each comes back at most once.
    let mut seen = HashSet::new();
    let mut resent = 0;
    for number in 0u32..1000 {
        let mut payload = vec![0u8; 1008];
        payload[..4].copy_from_slice(&number.to_le_bytes());
        loop {
            connection.send_datagram(&payload).expect("send");
            match connection.recv_datagram(within(Duration::from_secs(2))) {
                Ok(echo) => {
                    let got = u32::from_le_bytes(echo[..4].try_into().unwrap());
                    assert!(seen.insert(got), "datagram {got} arrived twice");
                    assert_eq!(echo.len(), 1008);
                    if got == number {
                        break;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                    resent += 1;
                    assert!(resent < 50, "too many datagrams lost on loopback");
                }
                Err(error) => panic!("{error}"),
            }
        }
    }
    assert_eq!(seen.len(), 1000);
}

#[test]
fn idle_timeout_fires_with_a_silent_peer() {
    let (_server, identity, address) = echo_server(Config::server());
    let relay = Relay::start(address);
    let connection = client()
        .connect(relay.address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    let start = Instant::now();
    relay.silent.store(true, Ordering::Release);
    let reason = connection.wait_closed(within(Duration::from_secs(10)));
    let after = start.elapsed();
    assert_eq!(reason, Some(Reason::TimedOut));
    // The keep-alive after 2 seconds of silence starts the 5 seconds again: 7 is the usual end.
    assert!(
        after >= Duration::from_millis(4500) && after < Duration::from_secs(9),
        "idle timeout after {after:?}"
    );
}

#[test]
fn keep_alives_hold_an_idle_connection() {
    let (_server, identity, address) = echo_server(Config::server());
    let connection = client()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    // Nothing from the application for longer than the idle timeout.
    assert_eq!(connection.wait_closed(within(Duration::from_secs(8))), None);
    let data = pattern(1000);
    assert_eq!(
        echo_through(&connection, &data, Duration::from_secs(SLACK)),
        data
    );
}

#[test]
fn close_code_and_reason_arrive_after_the_last_answer() {
    let identity = identity(1);
    let server = Endpoint::server(loopback(), &identity, Config::server()).unwrap();
    let address = server.local_addr().unwrap();
    let kicker = std::thread::spawn(move || {
        let connection = server
            .accept(within(Duration::from_secs(SLACK)))
            .expect("accept");
        let stream = connection
            .accept_bi(within(Duration::from_secs(SLACK)))
            .expect("stream");
        let mut line = [0u8; 5];
        stream
            .read(&mut line, within(Duration::from_secs(SLACK)))
            .expect("request");
        stream
            .write_all(b"ERROR kicked\n", within(Duration::from_secs(SLACK)))
            .unwrap();
        stream.finish().unwrap();
        // The answer is acknowledged before the close, so it is never lost.
        stream
            .wait_finished(within(Duration::from_secs(SLACK)))
            .unwrap();
        connection.close(Close::Kicked.code(), "kicked");
        assert_eq!(
            connection.closed(),
            Some(Reason::Local {
                code: 1,
                reason: "kicked".into()
            })
        );
        server
    });
    let connection = client()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    let stream = connection.open_bi(None).unwrap();
    stream.write_all(b"POLL\n", None).unwrap();
    let answer = read_to_end(&stream, within(Duration::from_secs(SLACK))).expect("answer");
    assert_eq!(answer, b"ERROR kicked\n");
    let reason = connection
        .wait_closed(within(Duration::from_secs(SLACK)))
        .expect("closed");
    assert_eq!(
        reason,
        Reason::Closed {
            code: 1,
            reason: "kicked".into()
        }
    );
    assert_eq!(reason.close(), Some(Close::Kicked));
    // Streams of a closed connection fail with the reason.
    let error = connection.open_bi(None).and_then(|stream| {
        stream.write_all(b"x", None)?;
        Ok(())
    });
    let error = error.expect_err("closed");
    assert_eq!(Reason::of(&error), Some(&reason));
    let _server = kicker.join().unwrap();
}

#[test]
fn connect_gives_up_after_three_seconds() {
    // A port that answers nothing (bound, never read) and one that is closed (ICMP).
    let silent = std::net::UdpSocket::bind(loopback()).unwrap();
    let closed = std::net::UdpSocket::bind(loopback()).unwrap();
    let closed_address = closed.local_addr().unwrap();
    drop(closed);
    for address in [silent.local_addr().unwrap(), closed_address] {
        let start = Instant::now();
        let error = strict_client()
            .connect(address, Trust::Key([7; 32].into()))
            .expect_err("nobody there");
        let after = start.elapsed();
        assert_eq!(error, Reason::TimedOut);
        assert!(
            after >= Duration::from_millis(2900) && after < Duration::from_secs(6),
            "gave up after {after:?}"
        );
    }
}

#[test]
fn the_321st_connection_is_refused() {
    let (server, identity, address) = echo_server(Config::server());
    let client = client();
    let mut connections = Vec::new();
    for _ in 0..320 {
        connections.push(
            client
                .connect(address, Trust::Key(identity.fingerprint()))
                .expect("connect"),
        );
    }
    let refused = client
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect_err("full");
    assert_eq!(refused, Reason::Refused);
    assert_eq!(refused.close(), Some(Close::Full));
    assert_eq!(server.connections(), 320);

    // A place frees once a connection is gone.
    connections.pop().unwrap().close(Close::Left.code(), "left");
    let deadline = Instant::now() + Duration::from_secs(SLACK);
    loop {
        match client.connect(address, Trust::Key(identity.fingerprint())) {
            Ok(connection) => {
                connections.push(connection);
                break;
            }
            Err(Reason::Refused) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(error) => panic!("{error}"),
        }
    }
}

#[test]
fn handshakes_per_address_are_limited() {
    let mut config = Config::server();
    config.limits = Limits {
        handshakes_per_ip: 20,
        exempt_loopback: false,
        ..Limits::default()
    };
    let (_server, identity, address) = echo_server(config);
    let client = client();
    let mut connections = Vec::new();
    for _ in 0..20 {
        connections.push(
            client
                .connect(address, Trust::Key(identity.fingerprint()))
                .expect("connect"),
        );
    }
    connections.clear();
    // Closing them does not give the handshakes back within the window.
    let error = client
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect_err("limited");
    assert_eq!(error, Reason::Refused);
}

#[test]
fn connections_per_address_are_limited() {
    let mut config = Config::server();
    config.limits = Limits {
        connections_per_ip: 3,
        exempt_loopback: false,
        // Address validation for loopback too, so the Retry path is covered.
        retry_loopback: true,
        ..Limits::default()
    };
    let (_server, identity, address) = echo_server(config);
    let client = client();
    let connections: Vec<_> = (0..3)
        .map(|_| {
            client
                .connect(address, Trust::Key(identity.fingerprint()))
                .expect("connect")
        })
        .collect();
    let data = pattern(5000);
    assert_eq!(
        echo_through(&connections[0], &data, Duration::from_secs(SLACK)),
        data
    );
    let error = client
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect_err("limited");
    assert_eq!(error, Reason::Refused);
}

#[test]
fn another_alpn_reads_as_version() {
    let (_server, identity, address) = echo_server(Config::server());
    let mut config = Config::game();
    config.alpn = b"romevi/0".to_vec();
    let error = Endpoint::client(loopback(), config)
        .unwrap()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect_err("alpn");
    assert_eq!(error, Reason::Version);
}

#[test]
fn a_wrong_key_is_refused_before_any_stream() {
    let identity = identity(1);
    let server = Endpoint::server(loopback(), &identity, Config::server()).unwrap();
    let address = server.local_addr().unwrap();
    let error = client()
        .connect(address, Trust::Key(common::identity(2).fingerprint()))
        .expect_err("wrong key");
    assert_eq!(error, Reason::Identity);
    // The server never got a finished connection.
    let accepted = server.accept(within(Duration::from_millis(500)));
    assert_eq!(accepted.expect_err("none").kind(), io::ErrorKind::TimedOut);
}

#[test]
fn the_ninth_stream_waits() {
    let (_server, identity, address) = echo_server(Config::server());
    let connection = client()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    let streams: Vec<_> = (0..8)
        .map(|_| {
            let stream = connection
                .open_bi(within(Duration::from_secs(SLACK)))
                .unwrap();
            stream.write_all(b"x", None).unwrap();
            stream
        })
        .collect();
    let error = connection
        .open_bi(within(Duration::from_millis(300)))
        .expect_err("limit");
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    // Two streams end both ways: quinn grants new streams once an eighth of the limit is free.
    for stream in &streams[..2] {
        stream.finish().unwrap();
        assert_eq!(
            read_to_end(stream, within(Duration::from_secs(SLACK))).unwrap(),
            b"x"
        );
    }
    let ninth = connection.open_bi(within(Duration::from_secs(SLACK)));
    drop(streams);
    ninth.expect("a place freed");
}

#[test]
fn a_stalled_reader_bounds_what_the_writer_queues() {
    let identity = identity(1);
    let server = Endpoint::server(loopback(), &identity, Config::server()).unwrap();
    let address = server.local_addr().unwrap();
    let holder = std::thread::spawn(move || {
        let connection = server.accept(None).unwrap();
        let stream = connection.accept_bi(None).unwrap();
        // Never read; keep the stream until the client is done.
        let _ = connection.wait_closed(within(Duration::from_secs(20)));
        drop(stream);
    });
    let connection = client()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    let stream = connection.open_bi(None).unwrap();
    let chunk = vec![0u8; 16 * 1024];
    let mut written = 0usize;
    loop {
        match stream.write(&chunk, within(Duration::from_secs(2))) {
            Ok(n) => written += n,
            Err(error) if error.kind() == io::ErrorKind::TimedOut => break,
            Err(error) => panic!("{error}"),
        }
    }
    let window = Config::server().stream_receive_window as usize;
    assert!(
        written <= window,
        "{written} bytes accepted past the reader's {window}-byte window"
    );
    assert!(written >= window / 2, "only {written} bytes accepted");
    connection.close(Close::Left.code(), "done");
    holder.join().unwrap();
}

#[test]
fn a_client_moving_to_a_new_port_keeps_its_connection() {
    let identity = identity(1);
    let server = Endpoint::server(loopback(), &identity, Config::server()).unwrap();
    serve_echo(&server);
    let address = server.local_addr().unwrap();
    let client = client();
    let connection = client
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    let data = pattern(20_000);
    assert_eq!(
        echo_through(&connection, &data, Duration::from_secs(SLACK)),
        data
    );
    let before = client.local_addr().unwrap();
    client.rebind().unwrap();
    let after = client.local_addr().unwrap();
    assert_ne!(before.port(), after.port());
    assert_eq!(
        echo_through(&connection, &data, Duration::from_secs(SLACK)),
        data
    );
    connection.send_datagram(b"still here").unwrap();
    assert_eq!(
        &connection
            .recv_datagram(within(Duration::from_secs(SLACK)))
            .unwrap()[..],
        b"still here"
    );
    assert_eq!(connection.closed(), None);
}

#[test]
fn a_vanished_client_does_not_stop_the_server_socket() {
    let (server, identity, address) = echo_server(Config::server());
    let mut relay = Relay::start(address);
    let doomed = client()
        .connect(relay.address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    // The server's next packets to the relay meet a closed port (ICMP port unreachable).
    relay.vanish();
    std::thread::sleep(Duration::from_secs(3));
    let connection = client()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect after the ICMP");
    let data = pattern(10_000);
    assert_eq!(
        echo_through(&connection, &data, Duration::from_secs(SLACK)),
        data
    );
    drop(doomed);
    assert!(server.connections() >= 1);
}

/// QUIC tells of a datagram only when none waited before it: one that came before its connection
/// was accepted must not keep those after it from being heard.
#[test]
fn datagrams_from_before_the_accept_are_heard_after_it() {
    let identity = identity(1);
    let server = Endpoint::server(loopback(), &identity, Config::server()).unwrap();
    let address = server.local_addr().unwrap();
    let (heard, hears) = std::sync::mpsc::channel();
    let listening = server.clone();
    std::thread::spawn(move || {
        while let Ok((_connection, data)) = listening.recv_datagram(None) {
            let _ = heard.send(data);
        }
    });
    let connection = client()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    connection.send_datagram(b"before").unwrap();
    // Long enough for the listener to look at it and find its connection not accepted.
    assert!(hears.recv_timeout(Duration::from_millis(300)).is_err());
    let _accepted = server.accept(within(Duration::from_secs(5))).unwrap();
    connection.send_datagram(b"after").unwrap();
    for expected in [&b"before"[..], b"after"] {
        let data = hears.recv_timeout(Duration::from_secs(5)).expect("heard");
        assert_eq!(data[..], *expected);
    }
}

#[test]
fn a_64_mib_stream_while_datagrams_keep_flowing() {
    const SIZE: usize = 64 * 1024 * 1024;
    let identity = identity(1);
    let server = Endpoint::server(loopback(), &identity, Config::server()).unwrap();
    let address = server.local_addr().unwrap();
    let sink = {
        let server = server.clone();
        std::thread::spawn(move || {
            let connection = server.accept(None).unwrap();
            let stream = connection.accept_bi(None).unwrap();
            let received = read_to_end(&stream, None).unwrap().len();
            stream.finish().unwrap();
            stream.wait_finished(None).unwrap();
            // Kept until the pinger is done: a connection let go of closes under its last ping.
            (connection, received)
        })
    };
    {
        let server = server.clone();
        std::thread::spawn(move || {
            while let Ok((connection, data)) = server.recv_datagram(None) {
                let _ = connection.send_datagram(&data);
            }
        });
    }
    let connection = client()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    let done = Arc::new(AtomicBool::new(false));
    let echoes = Arc::new(AtomicU64::new(0));
    let pinger = {
        let (connection, done, echoes) = (connection.clone(), done.clone(), echoes.clone());
        std::thread::spawn(move || {
            let mut longest = Duration::ZERO;
            let mut last = Instant::now();
            while !done.load(Ordering::Acquire) {
                connection.send_datagram(&[0u8; 1008]).unwrap();
                let tick = Instant::now() + Duration::from_millis(50);
                while let Ok(_echo) = connection.recv_datagram(Some(tick)) {
                    echoes.fetch_add(1, Ordering::Relaxed);
                    longest = longest.max(last.elapsed());
                    last = Instant::now();
                }
            }
            longest
        })
    };
    let start = Instant::now();
    let stream = connection.open_bi(None).unwrap();
    let block = vec![0x5au8; 256 * 1024];
    for _ in 0..SIZE / block.len() {
        stream
            .write_all(&block, within(Duration::from_secs(30)))
            .unwrap();
    }
    stream.finish().unwrap();
    assert_eq!(
        read_to_end(&stream, within(Duration::from_secs(60)))
            .unwrap()
            .len(),
        0
    );
    let elapsed = start.elapsed();
    done.store(true, Ordering::Release);
    let longest_gap = pinger.join().unwrap();
    let (_connection, received) = sink.join().unwrap();
    assert_eq!(received, SIZE);
    let rate = SIZE as f64 / elapsed.as_secs_f64() / (1024.0 * 1024.0);
    let echoes = echoes.load(Ordering::Relaxed);
    println!(
        "64 MiB in {elapsed:?} ({rate:.1} MiB/s); {echoes} datagram echoes, longest gap {longest_gap:?}"
    );
    let expected = (elapsed.as_secs_f64() * 20.0) as u64;
    // Datagrams keep flowing: at least a quarter of the 20 Hz even on a busy machine.
    assert!(
        echoes * 4 >= expected,
        "{echoes} datagram echoes in {elapsed:?}"
    );
    assert!(
        longest_gap < Duration::from_secs(2),
        "datagrams stalled {longest_gap:?}"
    );
}

#[test]
fn dropping_the_last_handle_closes_with_code_0() {
    let identity = identity(1);
    let server = Endpoint::server(loopback(), &identity, Config::server()).unwrap();
    let address = server.local_addr().unwrap();
    let connection = client()
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect("connect");
    let accepted = server.accept(within(Duration::from_secs(SLACK))).unwrap();
    let copy = connection.clone();
    drop(connection);
    assert_eq!(
        accepted.wait_closed(within(Duration::from_millis(300))),
        None
    );
    drop(copy);
    assert_eq!(
        accepted.wait_closed(within(Duration::from_secs(SLACK))),
        Some(Reason::Closed {
            code: 0,
            reason: String::new()
        })
    );
}

#[test]
fn a_stopping_server_closes_every_connection() {
    let (server, identity, address) = echo_server(Config::server());
    let client = client();
    let connections: Vec<_> = (0..3)
        .map(|_| {
            client
                .connect(address, Trust::Key(identity.fingerprint()))
                .expect("connect")
        })
        .collect();
    // One round trip on each: the server has the client's handshake done too. A server that
    // stops during a handshake may only say so as a transport error, with no code of its own.
    for connection in &connections {
        assert_eq!(
            echo_through(connection, b"up", Duration::from_secs(SLACK)),
            b"up"
        );
    }
    server.close(Close::Stopping.code(), "stopping");
    for connection in &connections {
        let reason = connection
            .wait_closed(within(Duration::from_secs(SLACK)))
            .expect("closed");
        assert_eq!(reason.close(), Some(Close::Stopping));
    }
    assert!(server.wait_idle(within(Duration::from_secs(SLACK))));
    assert_eq!(
        Reason::of(&server.accept(None).expect_err("stopped")),
        Some(&Reason::Stopped)
    );
    let refused = client
        .connect(address, Trust::Key(identity.fingerprint()))
        .expect_err("closed server");
    assert!(
        matches!(refused, Reason::Refused | Reason::TimedOut | Reason::Reset),
        "{refused:?}"
    );
}
