// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::quic_look::MIN_INITIAL;

/// A first packet that looks like a QUIC version 1 Initial.
fn initial() -> Vec<u8> {
    let mut packet = vec![0u8; MIN_INITIAL];
    packet[0] = 0xc0;
    packet[1..5].copy_from_slice(&1u32.to_be_bytes());
    packet
}

/// A short-header packet of a known flow.
const SHORT: [u8; 64] = [0x40; 64];

fn player(ip: u8, port: u16) -> SocketAddr {
    SocketAddr::from(([203, 0, 113, ip], port))
}

fn table(limits: FlowLimits) -> (Flows, Instant) {
    let now = Instant::now();
    (Flows::new(now, limits), now)
}

#[test]
fn junk_makes_no_flow() {
    let (mut flows, now) = table(FlowLimits::default());
    assert!(!flows.admit(now, player(1, 1), &[0u8; 1300]));
    assert!(!flows.admit(now, player(1, 1), &initial()[..1100]));
    assert_eq!(flows.flow(&player(1, 1)), None);
    assert_eq!(flows.stats().refused_new, 2);
    assert!(flows.admit(now, player(1, 1), &initial()));
    assert_eq!(flows.flow(&player(1, 1)), Some(false));
}

#[test]
fn new_flows_are_budgeted_for_all_addresses() {
    let limits = FlowLimits {
        new_flows_per_second: 5,
        ..FlowLimits::default()
    };
    let (mut flows, now) = table(limits);
    let admitted = (1..=10)
        .filter(|ip| flows.admit(now, player(*ip, 1), &initial()))
        .count();
    assert_eq!(admitted, 5);
    let later = now + Duration::from_secs(1);
    assert!(flows.admit(later, player(20, 1), &initial()));
}

#[test]
fn one_ip_gets_its_burst_then_its_rate() {
    let (mut flows, now) = table(FlowLimits::default());
    let admitted = (1..=40)
        .filter(|port| flows.admit(now, player(1, *port), &initial()))
        .count();
    assert_eq!(admitted, 16, "a burst of twice 8");
    let later = now + Duration::from_millis(500);
    let more = (100..120)
        .filter(|port| flows.admit(later, player(1, *port), &initial()))
        .count();
    assert_eq!(more, 4, "8 a second");
    assert!(flows.admit(later, player(2, 1), &initial()), "another IP");
}

#[test]
fn an_ipv6_network_counts_as_one() {
    let limits = FlowLimits {
        flows_per_ip: 2,
        ..FlowLimits::default()
    };
    let (mut flows, now) = table(limits);
    let address = |host: u16| SocketAddr::from(([0x2001, 0xdb8, 0, 1, 0, 0, 0, host], 9));
    assert!(flows.admit(now, address(1), &initial()));
    assert!(flows.admit(now, address(2), &initial()));
    assert!(!flows.admit(now, address(3), &initial()));
    let other = SocketAddr::from(([0x2001, 0xdb8, 0, 2, 0, 0, 0, 1], 9));
    assert!(flows.admit(now, other, &initial()));
}

#[test]
fn flows_at_once_from_one_ip_are_capped() {
    let limits = FlowLimits {
        flows_per_ip: 3,
        ..FlowLimits::default()
    };
    let (mut flows, now) = table(limits);
    let admitted = (1..=6)
        .filter(|port| flows.admit(now, player(1, *port), &initial()))
        .count();
    assert_eq!(admitted, 3);
    // One ends: room for one more.
    let idle = now + FLOW_LIFETIME;
    assert!(flows.admit(idle - Duration::from_secs(1), player(1, 1), &SHORT));
    flows.sweep(idle);
    assert_eq!(flows.stats().flows, 1);
    assert!(flows.admit(idle, player(1, 7), &initial()));
}

#[test]
fn a_full_table_evicts_the_oldest_unverified_flow_never_a_verified_one() {
    let limits = FlowLimits {
        max_flows: 3,
        ..FlowLimits::default()
    };
    let (mut flows, now) = table(limits);
    let step = Duration::from_millis(10);
    for ip in 1..=3u8 {
        assert!(flows.admit(now + step * u32::from(ip), player(ip, 1), &initial()));
    }
    assert!(flows.reply(now, player(1, 1), true, 100));
    let later = now + step * 10;
    assert!(flows.admit(later, player(4, 1), &initial()));
    assert_eq!(flows.flow(&player(1, 1)), Some(true), "verified stays");
    assert_eq!(
        flows.flow(&player(2, 1)),
        None,
        "the oldest unverified went"
    );
    assert_eq!(flows.flow(&player(3, 1)), Some(false));
    // A table of verified flows refuses the new one.
    for ip in [3u8, 4] {
        assert!(flows.reply(later, player(ip, 1), true, 100));
    }
    assert!(!flows.admit(later, player(5, 1), &initial()));
    assert_eq!(flows.stats().flows, 3);
}

#[test]
fn unverified_flows_are_slow_and_verified_ones_fast() {
    let (mut flows, now) = table(FlowLimits::default());
    let one = player(1, 1);
    assert!(flows.admit(now, one, &initial()));
    let passed = (0..100).filter(|_| flows.admit(now, one, &SHORT)).count();
    assert_eq!(passed, 29, "30 a second, the first packet included");
    assert!(flows.stats().refused_rate > 0);
    assert!(flows.reply(now, one, true, 100));
    let passed = (0..3000).filter(|_| flows.admit(now, one, &SHORT)).count();
    assert_eq!(passed, 2000);
}

#[test]
fn the_byte_cap_holds_unverified_flows_to_a_tenth() {
    let limits = FlowLimits {
        to_server_mbit: 1,
        unverified_packets_per_second: 10_000,
        ..FlowLimits::default()
    };
    let (mut flows, now) = table(limits);
    let one = player(1, 1);
    let packet = [0x40u8; 1250];
    assert!(flows.admit(now, one, &initial()));
    // 125 000 bytes a second, a tenth for unverified flows: 12 500 bytes, 10 packets of 1250.
    let passed = (0..100).filter(|_| flows.admit(now, one, &packet)).count();
    assert_eq!(passed, 10);
    let two = player(2, 1);
    assert!(flows.admit(now, two, &initial()));
    flows.reply(now, two, true, 0);
    let passed = (0..200).filter(|_| flows.admit(now, two, &packet)).count();
    assert!(passed > 80 && passed < 100, "the rest of the cap: {passed}");
}

#[test]
fn the_server_reaches_only_addresses_that_sent_first() {
    let (mut flows, now) = table(FlowLimits::default());
    assert!(!flows.reply(now, player(9, 9), true, 100));
    assert_eq!(flows.flow(&player(9, 9)), None);
    assert!(flows.admit(now, player(9, 9), &initial()));
    assert!(flows.reply(now, player(9, 9), false, 100));
    assert_eq!(flows.flow(&player(9, 9)), Some(false));
    assert_eq!(flows.stats().bytes_to_players, 100);
}

#[test]
fn flows_end_unheard_and_senders_are_forgotten() {
    let (mut flows, now) = table(FlowLimits::default());
    assert!(flows.admit(now, player(1, 1), &initial()));
    assert!(flows.admit(now, player(2, 1), &initial()));
    let half = now + FLOW_LIFETIME / 2;
    assert!(flows.reply(half, player(1, 1), false, 10));
    flows.sweep(now + FLOW_LIFETIME);
    assert_eq!(
        flows.flow(&player(1, 1)),
        Some(false),
        "heard from the server"
    );
    assert_eq!(flows.flow(&player(2, 1)), None);
    flows.sweep(half + FLOW_LIFETIME);
    assert_eq!(flows.stats().flows, 0);
    assert!(flows.senders.is_empty());
    let stats = flows.stats();
    assert_eq!(stats.bytes_to_server, 2 * MIN_INITIAL as u64);
}
