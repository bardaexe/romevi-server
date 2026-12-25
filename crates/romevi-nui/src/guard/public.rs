// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which addresses are on the internet. Everything else is this PC, its network, or a block set
//! aside for a special use, and a page never reaches it ([`public`]).
//!
//! An IPv6 address that carries an IPv4 address in the form every system reads as that IPv4
//! address (`::ffff:a.b.c.d`) is judged as the IPv4 address, and so is one of NAT64's own block
//! ([`NAT64`]): on a network that has IPv6 only, that is how every site with an IPv4 address alone
//! answers. The other forms that carry one (6to4, Teredo, the old IPv4-compatible form) are refused
//! outright: what they lead to is decided by a gateway on the player's network.
//!
//! One special block is let through on purpose: `198.18.0.0/15` (network benchmarking, RFC 2544). VPN
//! programs that look names up at the far end answer every name with an address of that block and
//! carry the connection to the site themselves; refused, their users' pages would reach no site at
//! all. No home network uses it, and a page connects with a certificate check in any case.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// An IPv4 block: its first address and how many leading bits are fixed.
struct Block4 {
    first: Ipv4Addr,
    prefix: u32,
}

/// An IPv6 block: its first address and how many leading bits are fixed.
struct Block6 {
    first: Ipv6Addr,
    prefix: u32,
}

impl Block4 {
    fn holds(&self, address: Ipv4Addr) -> bool {
        let mask = u32::MAX.checked_shl(u32::BITS - self.prefix).unwrap_or(0);
        address.to_bits() & mask == self.first.to_bits() & mask
    }
}

impl Block6 {
    fn holds(&self, address: Ipv6Addr) -> bool {
        let mask = u128::MAX.checked_shl(u128::BITS - self.prefix).unwrap_or(0);
        address.to_bits() & mask == self.first.to_bits() & mask
    }
}

/// `0.0.0.0/8`: "this network" (RFC 791, RFC 1122 section 3.2.1.3).
const THIS_NETWORK: Block4 = Block4 {
    first: Ipv4Addr::new(0, 0, 0, 0),
    prefix: 8,
};
/// `10.0.0.0/8`: private networks (RFC 1918).
const PRIVATE_10: Block4 = Block4 {
    first: Ipv4Addr::new(10, 0, 0, 0),
    prefix: 8,
};
/// `100.64.0.0/10`: carrier-grade NAT, shared between a provider's customers (RFC 6598).
const SHARED_CGNAT: Block4 = Block4 {
    first: Ipv4Addr::new(100, 64, 0, 0),
    prefix: 10,
};
/// `127.0.0.0/8`: this PC (RFC 1122 section 3.2.1.3).
const LOOPBACK_4: Block4 = Block4 {
    first: Ipv4Addr::new(127, 0, 0, 0),
    prefix: 8,
};
/// `169.254.0.0/16`: link-local, a network cable's own addresses (RFC 3927).
const LINK_LOCAL_4: Block4 = Block4 {
    first: Ipv4Addr::new(169, 254, 0, 0),
    prefix: 16,
};
/// `172.16.0.0/12`: private networks (RFC 1918).
const PRIVATE_172: Block4 = Block4 {
    first: Ipv4Addr::new(172, 16, 0, 0),
    prefix: 12,
};
/// `192.0.0.0/24`: IETF protocol assignments (RFC 6890).
const PROTOCOL_ASSIGNMENTS: Block4 = Block4 {
    first: Ipv4Addr::new(192, 0, 0, 0),
    prefix: 24,
};
/// `192.0.2.0/24`: documentation, TEST-NET-1 (RFC 5737).
const TEST_NET_1: Block4 = Block4 {
    first: Ipv4Addr::new(192, 0, 2, 0),
    prefix: 24,
};
/// `192.88.99.0/24`: the old 6to4 relay anycast (RFC 7526).
const RELAY_6TO4: Block4 = Block4 {
    first: Ipv4Addr::new(192, 88, 99, 0),
    prefix: 24,
};
/// `192.168.0.0/16`: private networks (RFC 1918).
const PRIVATE_192: Block4 = Block4 {
    first: Ipv4Addr::new(192, 168, 0, 0),
    prefix: 16,
};
/// `198.51.100.0/24`: documentation, TEST-NET-2 (RFC 5737).
const TEST_NET_2: Block4 = Block4 {
    first: Ipv4Addr::new(198, 51, 100, 0),
    prefix: 24,
};
/// `203.0.113.0/24`: documentation, TEST-NET-3 (RFC 5737).
const TEST_NET_3: Block4 = Block4 {
    first: Ipv4Addr::new(203, 0, 113, 0),
    prefix: 24,
};
/// `224.0.0.0/4`: multicast (RFC 5771).
const MULTICAST_4: Block4 = Block4 {
    first: Ipv4Addr::new(224, 0, 0, 0),
    prefix: 4,
};
/// `240.0.0.0/4`: reserved (RFC 1112 section 4), with the broadcast address `255.255.255.255`
/// (RFC 919).
const RESERVED_4: Block4 = Block4 {
    first: Ipv4Addr::new(240, 0, 0, 0),
    prefix: 4,
};

/// The IPv4 blocks a page never reaches.
const REFUSED_4: [Block4; 14] = [
    THIS_NETWORK,
    PRIVATE_10,
    SHARED_CGNAT,
    LOOPBACK_4,
    LINK_LOCAL_4,
    PRIVATE_172,
    PROTOCOL_ASSIGNMENTS,
    TEST_NET_1,
    RELAY_6TO4,
    PRIVATE_192,
    TEST_NET_2,
    TEST_NET_3,
    MULTICAST_4,
    RESERVED_4,
];

/// `2000::/3`: global unicast (RFC 4291 section 2.4). Every IPv6 address outside it is refused:
/// `::`, `::1`, unique-local `fc00::/7`, link-local `fe80::/10`, multicast `ff00::/8`, NAT64
/// for a local network `64:ff9b:1::/48` (RFC 8215), and the IPv4-compatible form; but [`NAT64`]'s.
const GLOBAL_UNICAST: Block6 = Block6 {
    first: Ipv6Addr::new(0x2000, 0, 0, 0, 0, 0, 0, 0),
    prefix: 3,
};
/// `64:ff9b::/96`: NAT64 (RFC 6052), an IPv4 address in the last 32 bits. By that RFC it never stands for
/// an address that is not on the internet, and such a one is refused here all the same.
const NAT64: Block6 = Block6 {
    first: Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0, 0),
    prefix: 96,
};
/// `2001::/23`: IETF protocol assignments (RFC 2928): Teredo `2001::/32` (RFC 4380),
/// benchmarking `2001:2::/48` (RFC 5180), ORCHID (RFC 7343) and the other special-purpose blocks.
const PROTOCOL_ASSIGNMENTS_6: Block6 = Block6 {
    first: Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0),
    prefix: 23,
};
/// `2001:db8::/32`: documentation (RFC 3849).
const DOCUMENTATION_6: Block6 = Block6 {
    first: Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 0),
    prefix: 32,
};
/// `2002::/16`: 6to4, which carries an IPv4 address (RFC 3056).
const SIX_TO_FOUR: Block6 = Block6 {
    first: Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0),
    prefix: 16,
};
/// `3fff::/20`: documentation (RFC 9637).
const DOCUMENTATION_6_WIDE: Block6 = Block6 {
    first: Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0),
    prefix: 20,
};

/// The blocks inside [`GLOBAL_UNICAST`] a page never reaches.
const REFUSED_6: [Block6; 4] = [
    PROTOCOL_ASSIGNMENTS_6,
    DOCUMENTATION_6,
    SIX_TO_FOUR,
    DOCUMENTATION_6_WIDE,
];

/// Whether `address` is on the internet: not this PC, its network or a reserved block.
pub fn public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => public_4(address),
        // The last 32 bits are the IPv4 address.
        IpAddr::V6(address) if NAT64.holds(address) => {
            public_4(Ipv4Addr::from_bits(address.to_bits() as u32))
        }
        IpAddr::V6(address) => match address.to_ipv4_mapped() {
            Some(mapped) => public_4(mapped),
            None => public_6(address),
        },
    }
}

fn public_4(address: Ipv4Addr) -> bool {
    !REFUSED_4.iter().any(|block| block.holds(address))
}

fn public_6(address: Ipv6Addr) -> bool {
    GLOBAL_UNICAST.holds(address) && !REFUSED_6.iter().any(|block| block.holds(address))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn this_pc_its_network_and_reserved_blocks_are_refused() {
        for refused in [
            "0.0.0.0",
            "0.255.255.255",
            "10.0.0.1",
            "10.255.255.255",
            "100.64.0.0",
            "100.127.255.255",
            "127.0.0.1",
            "127.255.255.254",
            "169.254.1.1",
            "172.16.0.0",
            "172.31.255.255",
            "192.0.0.170",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.0.1",
            "192.168.255.255",
            "198.51.100.7",
            "203.0.113.9",
            "224.0.0.1",
            "239.255.255.250",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:192.168.1.1",
            "::ffff:127.0.0.1",
            "::192.168.1.1",
            "::8.8.8.8",
            "64:ff9b::c0a8:101",
            "64:ff9b::7f00:1",
            "64:ff9b::a00:1",
            "64:ff9b::1:808:808",
            "64:ff9b:1::1",
            "2001::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "2001:2::1",
            "2001:10::1",
            "2001:1ff:ffff::1",
            "2001:db8::1",
            "2002:c0a8:101::1",
            "2002:808:808::1",
            "3fff::1",
            "3fff:fff:ffff::1",
            "fc00::1",
            "fd00::1",
            "fe80::1",
            "febf::1",
            "ff02::1",
            "ff0e::1",
        ] {
            assert!(!public(address(refused)), "{refused} should be refused");
        }
    }

    #[test]
    fn the_internet_is_reached() {
        for allowed in [
            "8.8.8.8",
            "1.1.1.1",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "126.255.255.255",
            "128.0.0.0",
            "169.253.255.255",
            "172.15.255.255",
            "172.32.0.0",
            "192.0.1.1",
            "192.0.3.1",
            "192.167.255.255",
            "192.169.0.0",
            "198.17.255.255",
            "198.18.0.7",
            "198.19.255.255",
            "198.20.0.0",
            "223.255.255.255",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
            "2606:4700::1111",
            "2a00:1450::1",
            "2001:200::1",
            "2001:4860:4860::8888",
            "2003::1",
            "3ffe::1",
            "3fff:1000::1",
        ] {
            assert!(public(address(allowed)), "{allowed} should be reached");
        }
    }
}
