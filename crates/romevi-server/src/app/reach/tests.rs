// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the home network hears, the knocks, and what the heartbeat and the console say.
use super::*;
use crate::ServerOptions;
use std::net::UdpSocket;

fn server() -> Server {
    Server::bind(ServerOptions {
        listen: ([127, 0, 0, 1], 0).into(),
        capacity: 8,
        key: String::new(),
    })
    .unwrap()
}

#[test]
fn the_home_network_hears_the_server_s_port_and_key_while_it_runs() {
    let server = server();
    *server.shared.public_name.write().unwrap() = Some("Home".into());
    let answer = lan_answer(Arc::downgrade(&server.shared));
    let found = answer().unwrap();
    assert_eq!(found.port, server.local_addr().unwrap().port());
    assert_eq!(found.key, server.server_key().to_string());
    assert_eq!(found.info.name, "Home");
    assert!(found.valid());
    drop(server);
    assert!(answer().is_none());
}

#[test]
fn a_knock_leaves_from_the_server_s_own_socket() {
    let server = server();
    let player = UdpSocket::bind("127.0.0.1:0").unwrap();
    player
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    knock(&server.shared, &[player.local_addr().unwrap()]);
    let mut buffer = [0u8; 64];
    let (read, from) = player.recv_from(&mut buffer).unwrap();
    assert_eq!(&buffer[..read], romevi_quic::stun::KNOCK);
    assert_eq!(from, server.local_addr().unwrap());
}

#[test]
fn the_heartbeat_says_the_port_outside_only_when_the_router_keeps_it() {
    let server = server();
    let hub = &server.shared;
    assert_eq!(hub.reach.reached().outside_port, None);
    let outside: SocketAddr = "203.0.113.4:61000".parse().unwrap();
    let mut failed_before = false;
    note_outside(
        hub,
        Outside::from_answers(&[outside, outside], 2),
        &mut failed_before,
    );
    assert_eq!(hub.reach.reached().outside_port, Some(61000));
    assert_eq!(
        hub.reach_line(),
        "home network off · UPnP off · outside 203.0.113.4:61000 (punchable)"
    );
    // No answer keeps what was known.
    note_outside(hub, Outside::from_answers(&[], 2), &mut failed_before);
    assert!(failed_before);
    assert_eq!(hub.reach.reached().outside_port, Some(61000));
    // Another port to each STUN server: the router cannot be punched through.
    let elsewhere: SocketAddr = "203.0.113.4:61007".parse().unwrap();
    note_outside(
        hub,
        Outside::from_answers(&[outside, elsewhere], 2),
        &mut failed_before,
    );
    assert_eq!(hub.reach.reached().outside_port, None);
    assert!(hub.reach_line().ends_with("(the port changes)"));
}

#[test]
fn only_every_asked_stun_server_seeing_one_port_is_steady() {
    let outside: SocketAddr = "203.0.113.4:61000".parse().unwrap();
    assert!(Outside::from_answers(&[outside], 1).unwrap().steady);
    assert!(!Outside::from_answers(&[outside], 2).unwrap().steady);
    assert!(Outside::from_answers(&[], 2).is_none());
}
