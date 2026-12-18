// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The address the per-address limits count a connection under.
//!
//! An IPv4 address is one subscriber. An IPv6 subscriber is handed a whole network, at least a
//! /64, and can send from any address in it: counting each IPv6 address on its own would give one
//! machine billions of fresh limits. So an IPv6 address is counted as its /64 network.

use std::net::{IpAddr, Ipv6Addr};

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
}
