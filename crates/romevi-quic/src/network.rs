// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A network of addresses (`203.0.113.0/24`, `2001:db8:5::/48`): what [`crate::Limits::shared`]
//! lists. Pure.

use std::net::IpAddr;

/// The bits of an IPv4 address.
const IPV4_BITS: u8 = 32;
/// The bits of an IPv6 address.
const IPV6_BITS: u8 = 128;
/// The bits in front of the IPv4 address inside an IPv4-mapped IPv6 one (`::ffff:a.b.c.d`,
/// RFC 4291 section 2.5.5.2).
const MAPPED_PREFIX_BITS: u8 = IPV6_BITS - IPV4_BITS;

/// The addresses whose first `prefix` bits are those of `address`. An IPv4-mapped IPv6 network
/// is kept as the IPv4 one it is; the host bits are cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Network {
    address: IpAddr,
    prefix: u8,
}

impl Network {
    /// The network of `address`'s first `prefix` bits; none when `prefix` is longer than the
    /// address (or, for an IPv4-mapped one, shorter than its IPv4 part).
    pub fn new(address: IpAddr, prefix: u8) -> Option<Self> {
        let (address, prefix) = match address {
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => (IpAddr::V4(v4), prefix.checked_sub(MAPPED_PREFIX_BITS)?),
                None => (address, prefix),
            },
            IpAddr::V4(_) => (address, prefix),
        };
        if prefix > bits(address) {
            return None;
        }
        Some(Self {
            address: masked(address, prefix),
            prefix,
        })
    }

    /// One address alone (a /32 or a /128).
    pub fn single(address: IpAddr) -> Self {
        let address = address.to_canonical();
        Self {
            address,
            prefix: bits(address),
        }
    }

    /// The network's first address (its host bits cleared).
    pub fn address(&self) -> IpAddr {
        self.address
    }

    /// How many leading bits name the network.
    pub fn prefix(&self) -> u8 {
        self.prefix
    }

    /// Whether `ip` (an IPv4-mapped IPv6 one as its IPv4 address) is in the network.
    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        ip.is_ipv4() == self.address.is_ipv4() && masked(ip, self.prefix) == self.address
    }
}

impl std::fmt::Display for Network {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}/{}", self.address, self.prefix)
    }
}

/// The bits of `address`'s family.
fn bits(address: IpAddr) -> u8 {
    if address.is_ipv4() {
        IPV4_BITS
    } else {
        IPV6_BITS
    }
}

/// `address` with every bit past the first `prefix` cleared.
fn masked(address: IpAddr, prefix: u8) -> IpAddr {
    match address {
        IpAddr::V4(v4) => {
            let mask = u32::MAX
                .checked_shl(u32::from(IPV4_BITS - prefix))
                .unwrap_or(0);
            IpAddr::V4((u32::from(v4) & mask).into())
        }
        IpAddr::V6(v6) => {
            let mask = u128::MAX
                .checked_shl(u32::from(IPV6_BITS - prefix))
                .unwrap_or(0);
            IpAddr::V6((u128::from(v6) & mask).into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(text: &str) -> Network {
        let (address, prefix) = text.split_once('/').unwrap();
        Network::new(address.parse().unwrap(), prefix.parse().unwrap()).unwrap()
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn a_single_address_holds_only_itself() {
        let alone = Network::single(ip("203.0.113.7"));
        assert_eq!(alone.to_string(), "203.0.113.7/32");
        assert!(alone.contains(ip("203.0.113.7")));
        assert!(alone.contains(ip("::ffff:203.0.113.7")));
        assert!(!alone.contains(ip("203.0.113.8")));
        assert_eq!(Network::single(ip("::ffff:203.0.113.7")), alone);
    }

    #[test]
    fn an_ipv4_network_holds_its_addresses() {
        let block = network("198.51.100.77/24");
        assert_eq!(block.to_string(), "198.51.100.0/24");
        assert!(block.contains(ip("198.51.100.1")));
        assert!(block.contains(ip("198.51.100.255")));
        assert!(!block.contains(ip("198.51.101.1")));
        assert!(!block.contains(ip("2001:db8::1")));
        assert!(network("0.0.0.0/0").contains(ip("8.8.8.8")));
    }

    #[test]
    fn an_ipv6_network_holds_its_addresses() {
        let block = network("2001:db8:5:1::/48");
        assert_eq!(block.to_string(), "2001:db8:5::/48");
        assert!(block.contains(ip("2001:db8:5:ffff::1")));
        assert!(!block.contains(ip("2001:db8:6::1")));
        assert!(!block.contains(ip("198.51.100.1")));
    }

    #[test]
    fn a_mapped_network_is_the_ipv4_one() {
        assert_eq!(
            network("::ffff:198.51.100.0/120"),
            network("198.51.100.0/24")
        );
        assert!(Network::new(ip("::ffff:198.51.100.0"), 64).is_none());
        assert!(Network::new(ip("198.51.100.0"), 33).is_none());
        assert!(Network::new(ip("2001:db8::"), 129).is_none());
    }
}
