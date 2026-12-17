// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the home network hears, the knocks, and what the heartbeat and the console say.
use super::*;
use crate::{
    ServerOptions,
    net::reach::{Reach, ReachSettings},
};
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
fn the_heartbeat_says_the_reach_and_the_port_outside_once_known() {
    let server = server();
    let hub = &server.shared;
    assert_eq!(hub.reach.reached().reach, "everyone");
    assert_eq!(hub.reach.reached().outside_port, None);
    hub.reach
        .settings
        .set(ReachSettings {
            reach: Reach::Friends,
            ..ReachSettings::default()
        })
        .unwrap();
    let mut failed_before = false;
    note_outside(
        hub,
        Ok("203.0.113.4:61000".parse().unwrap()),
        &mut failed_before,
    );
    let reached = hub.reach.reached();
    assert_eq!(reached.reach, "friends");
    assert_eq!(reached.outside_port, Some(61000));
    // A failed question keeps what was known.
    note_outside(
        hub,
        Err(std::io::ErrorKind::TimedOut.into()),
        &mut failed_before,
    );
    assert!(failed_before);
    assert_eq!(hub.reach.reached().outside_port, Some(61000));
    assert_eq!(
        hub.reach_line(),
        "friends · home network off · UPnP off · outside 203.0.113.4:61000"
    );
}

#[test]
fn invites_are_off_at_home_and_need_the_portal() {
    let server = server();
    let hub = &server.shared;
    assert_eq!(
        hub.invite(24).unwrap_err(),
        "the server is not on the portal yet"
    );
    hub.reach
        .settings
        .set(ReachSettings {
            reach: Reach::Home,
            ..ReachSettings::default()
        })
        .unwrap();
    assert!(hub.uninvite().unwrap_err().starts_with("sv_reach is home"));
}
