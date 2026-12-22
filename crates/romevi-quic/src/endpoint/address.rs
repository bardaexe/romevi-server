// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Addresses: the one the per-address limits count a connection under, and the one a client's
//! socket is bound to.
//!
//! An IPv4 address is one subscriber. An IPv6 subscriber is handed a whole network, at least a
//! /64, and can send from any address in it: counting each IPv6 address on its own would give one
//! machine billions of fresh limits. So an IPv6 address is counted as its /64 network.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// The bits of an IPv6 address that name its network: the /64 every subscriber is given at
/// least (RFC 4291's interface identifiers are the other 64).
const IPV6_NETWORK_BITS: u32 = 64;

/// The address `ip` is counted under: an IPv4 address (an IPv4-mapped IPv6 one included) as it
/// is, an IPv6 address as its /64 network with the host bits cleared.
pub(super) fn counted(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => IpAddr::V6(network(v6)),
    }
}

/// The local address a client toward `server` binds (any free port): the loopback of its family
/// for a server on this PC, every address of its family otherwise. A socket on the loopback
/// is never offered to the firewall, so a client that only talks to this PC asks for nothing.
pub(super) fn local_toward(server: SocketAddr) -> SocketAddr {
    let ip: IpAddr = match server.ip() {
        IpAddr::V4(v4) if v4.is_loopback() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(v6) if v6.is_loopback() => Ipv6Addr::LOCALHOST.into(),
        IpAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        IpAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    SocketAddr::new(ip, 0)
}

/// The /64 network of an IPv6 address.
fn network(ip: Ipv6Addr) -> Ipv6Addr {
    let mask = u128::MAX << (u128::BITS - IPV6_NETWORK_BITS);
    Ipv6Addr::from(u128::from(ip) & mask)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted_text(text: &str) -> String {
        counted(text.parse().unwrap()).to_string()
    }

    #[test]
    fn ipv4_counts_as_itself() {
        assert_eq!(counted_text("203.0.113.7"), "203.0.113.7");
        assert_eq!(counted_text("::ffff:203.0.113.7"), "203.0.113.7");
    }

    #[test]
    fn ipv6_counts_as_its_network() {
        assert_eq!(
            counted_text("2001:db8:1:2:aaaa:bbbb:cccc:dddd"),
            "2001:db8:1:2::"
        );
        assert_eq!(
            counted_text("2001:db8:1:2::1"),
            counted_text("2001:db8:1:2:ffff::9")
        );
        assert_ne!(
            counted_text("2001:db8:1:2::1"),
            counted_text("2001:db8:1:3::1")
        );
    }

    #[test]
    fn a_client_binds_the_loopback_for_a_server_on_this_pc_only() {
        let local = |server: &str| local_toward(server.parse().unwrap()).to_string();
        assert_eq!(local("127.0.0.1:46060"), "127.0.0.1:0");
        assert_eq!(local("127.8.9.10:46060"), "127.0.0.1:0");
        assert_eq!(local("[::1]:46060"), "[::1]:0");
        for elsewhere in ["203.0.113.7:46060", "[2001:db8::1]:46060"] {
            let server: SocketAddr = elsewhere.parse().unwrap();
            let bound = local_toward(server);
            assert!(bound.ip().is_unspecified(), "{elsewhere}");
            assert_eq!((bound.is_ipv4(), bound.port()), (server.is_ipv4(), 0));
        }
    }
}
