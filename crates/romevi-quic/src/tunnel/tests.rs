// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::{net::SocketAddr, time::Instant};

use super::frame::seal_raw;
use super::*;

fn keys() -> Keys {
    Keys {
        to_server: Key::new([1; KEY_BYTES]),
        to_players: Key::new([2; KEY_BYTES]),
    }
}

fn address(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

fn sealed(key: &Key, counter: u64, frame: Frame<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    seal(key, counter, &frame, &mut out);
    out
}

fn packet(player: &str, payload: &[u8], verified: bool) -> Frame<'static> {
    Frame {
        kind: Kind::Packet,
        verified,
        player: Some(address(player)),
        payload: Vec::leak(payload.to_vec()),
    }
}

#[test]
fn frames_round_trip_for_both_families_and_every_kind() {
    let keys = keys();
    for (player, overhead) in [
        ("203.0.113.7:51000", OVERHEAD_V4),
        ("[2001:db8::7]:51000", OVERHEAD_V6),
    ] {
        let inner = b"\xc3quic packet bytes";
        let mut frame = sealed(&keys.to_server, 7, packet(player, inner, true));
        assert_eq!(frame.len(), inner.len() + overhead);
        assert_eq!(frame.len() - inner.len(), super::overhead(&address(player)));
        let opened = open(&keys.to_server, &mut frame).unwrap();
        assert_eq!(opened.counter, 7);
        assert_eq!(opened.kind, Kind::Packet);
        assert!(opened.verified);
        assert_eq!(opened.player, Some(address(player)));
        assert_eq!(&frame[opened.payload], inner);
    }
    for kind in [Kind::Ping, Kind::Pong] {
        let payload = [9u8; PING_ID_BYTES + 100];
        let frame = Frame {
            kind,
            verified: false,
            player: None,
            payload: &payload,
        };
        let mut bytes = sealed(&keys.to_players, 1, frame);
        assert_eq!(bytes.len(), payload.len() + OVERHEAD_V4);
        let opened = open(&keys.to_players, &mut bytes).unwrap();
        assert_eq!((opened.kind, opened.player), (kind, None));
        assert_eq!(&bytes[opened.payload], &payload[..]);
    }
}

#[test]
fn an_ipv4_mapped_player_travels_as_ipv4() {
    let keys = keys();
    let mut frame = sealed(
        &keys.to_server,
        1,
        packet("[::ffff:203.0.113.7]:5", b"x", false),
    );
    assert_eq!(frame.len(), 1 + OVERHEAD_V4);
    let opened = open(&keys.to_server, &mut frame).unwrap();
    assert_eq!(opened.player, Some(address("203.0.113.7:5")));
}

#[test]
fn changed_wrong_key_wrong_direction_reserved_and_short_frames_are_refused() {
    let keys = keys();
    let good = sealed(
        &keys.to_server,
        3,
        packet("203.0.113.7:51000", b"abc", false),
    );
    for at in 0..good.len() {
        let mut changed = good.clone();
        changed[at] ^= 0x01;
        assert!(open(&keys.to_server, &mut changed).is_err(), "byte {at}");
    }
    let other = Key::new([3; KEY_BYTES]);
    assert_eq!(open(&other, &mut good.clone()), Err(Refused::Tag));
    assert_eq!(open(&keys.to_players, &mut good.clone()), Err(Refused::Tag));
    assert_eq!(
        open(&keys.to_server, &mut good[..good.len() - 1].to_vec()),
        Err(Refused::Tag)
    );
    assert_eq!(
        open(&keys.to_server, &mut [MARK; 10]),
        Err(Refused::Malformed)
    );
    assert_eq!(
        open(&keys.to_server, &mut Vec::new()),
        Err(Refused::Malformed)
    );
    for flags in [0b0001_0000, 0b1000_0000, 0b0000_0011] {
        let mut reserved = Vec::new();
        seal_raw(
            &keys.to_server,
            4,
            (flags, &[0; 4], 1),
            b"abc",
            &mut reserved,
        );
        assert_eq!(
            open(&keys.to_server, &mut reserved),
            Err(Refused::Flags),
            "{flags:#b}"
        );
    }
}

#[test]
fn the_window_takes_each_counter_once_within_its_span() {
    let mut window = Window::new();
    assert!(!window.take(0), "counters start at 1");
    for counter in 1..=5 {
        assert!(window.take(counter));
    }
    assert!(!window.take(3), "a repeat");
    assert!(window.take(9));
    assert!(window.take(7), "reordered within the window");
    assert!(window.take(6));
    assert!(!window.take(7));
    assert!(window.take(9 + WINDOW - 1));
    assert!(window.take(10), "still inside");
    assert!(!window.take(9), "a repeat at the window's edge");
    assert!(window.take(2000 + WINDOW));
    assert!(!window.take(1999), "older than the window");
    assert!(window.take(2001), "inside again");
    assert_eq!(window.highest(), 2000 + WINDOW);
    // A jump past the whole window forgets everything behind it.
    let mut window = Window::new();
    assert!(window.take(5));
    assert!(window.take(5 + 10 * WINDOW));
    assert!(!window.take(5 + 9 * WINDOW));
}

#[test]
fn routes_end_unheard_and_come_back_with_a_frame() {
    let start = Instant::now();
    let player = address("203.0.113.7:51000");
    let relay = address("198.51.100.1:46070");
    let mut routes = Routes::new(2);
    assert!(routes.heard(player, relay, start));
    assert_eq!(
        routes.relay(&player, start + ROUTE_LIFETIME / 2),
        Some(relay)
    );
    assert_eq!(routes.relay(&player, start + ROUTE_LIFETIME), None);
    assert_eq!(routes.last_relay(&player), Some(relay), "until swept");
    routes.sweep(start + ROUTE_LIFETIME);
    assert_eq!(routes.last_relay(&player), None);
    assert!(routes.heard(player, relay, start + ROUTE_LIFETIME));
    assert_eq!(routes.relay(&player, start + ROUTE_LIFETIME), Some(relay));
}

#[test]
fn a_full_route_table_makes_room_only_from_ended_routes() {
    let start = Instant::now();
    let relay = address("198.51.100.1:46070");
    let mut routes = Routes::new(2);
    assert!(routes.heard(address("203.0.113.1:1"), relay, start));
    assert!(routes.heard(address("203.0.113.2:1"), relay, start));
    assert!(!routes.heard(address("203.0.113.3:1"), relay, start));
    assert!(
        routes.heard(address("203.0.113.2:1"), relay, start),
        "a renewal"
    );
    assert!(routes.heard(address("203.0.113.3:1"), relay, start + ROUTE_LIFETIME));
    assert_eq!(routes.len(), 1);
    routes.forget_relay(relay);
    assert_eq!(routes.len(), 0);
}

#[test]
fn only_real_player_addresses_are_admissible() {
    assert!(admissible(address("203.0.113.7:5"), false));
    assert!(admissible(address("[2001:db8::1]:5"), false));
    for refused in [
        "0.0.0.0:5",
        "[::]:5",
        "224.0.0.1:5",
        "[ff02::1]:5",
        "255.255.255.255:5",
        "203.0.113.7:0",
        "127.0.0.1:5",
        "[::1]:5",
        "[::ffff:127.0.0.1]:5",
    ] {
        assert!(!admissible(address(refused), false), "{refused}");
    }
    assert!(admissible(address("127.0.0.1:5"), true));
    assert!(!admissible(address("0.0.0.0:5"), true));
}
