// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where a socket is sent: the address in a Winsock `sockaddr`, read from its bytes. The layouts
//! are Winsock's own (`ws2def.h` `SOCKADDR_IN`, `ws2ipdef.h` `SOCKADDR_IN6`); anything else, or
//! fewer bytes than the layout needs, is no address ([`destination`] gives `None`).
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};

/// Winsock's `AF_INET` (`ws2def.h`).
pub const FAMILY_IPV4: u16 = 2;
/// Winsock's `AF_INET6` (`ws2def.h`; 23 on Windows, not Linux's 10).
pub const FAMILY_IPV6: u16 = 23;
/// The size of `SOCKADDR_IN` (`ws2def.h`): family, port, address, eight bytes of padding.
pub const SIZE_IPV4: usize = 16;
/// The size of `SOCKADDR_IN6` (`ws2ipdef.h`): family, port, flow, address, scope.
pub const SIZE_IPV6: usize = 28;

/// Where the family starts: the first field of every `sockaddr`, in the PC's byte order
/// (little-endian on every Windows this runs on).
const FAMILY_AT: usize = 0;
/// Where the port starts (`sin_port`, `sin6_port`), in network byte order.
const PORT_AT: usize = 2;
/// Where `SOCKADDR_IN`'s address starts (`sin_addr`).
const ADDRESS_IPV4_AT: usize = 4;
/// Where `SOCKADDR_IN6`'s flow information starts (`sin6_flowinfo`).
const FLOW_IPV6_AT: usize = 4;
/// Where `SOCKADDR_IN6`'s address starts (`sin6_addr`).
const ADDRESS_IPV6_AT: usize = 8;
/// Where `SOCKADDR_IN6`'s scope starts (`sin6_scope_id`).
const SCOPE_IPV6_AT: usize = 24;

/// The address and port `bytes` (a `sockaddr` of `bytes.len()` bytes) name, if it is IPv4 or
/// IPv6 and whole.
pub fn destination(bytes: &[u8]) -> Option<SocketAddr> {
    let family = u16::from_le_bytes(field(bytes, FAMILY_AT)?);
    let port = u16::from_be_bytes(field(bytes, PORT_AT)?);
    match family {
        FAMILY_IPV4 if bytes.len() >= SIZE_IPV4 => {
            let address = Ipv4Addr::from(field::<4>(bytes, ADDRESS_IPV4_AT)?);
            Some(SocketAddr::V4(SocketAddrV4::new(address, port)))
        }
        FAMILY_IPV6 if bytes.len() >= SIZE_IPV6 => {
            let address = Ipv6Addr::from(field::<16>(bytes, ADDRESS_IPV6_AT)?);
            let flow = u32::from_be_bytes(field(bytes, FLOW_IPV6_AT)?);
            let scope = u32::from_le_bytes(field(bytes, SCOPE_IPV6_AT)?);
            Some(SocketAddr::V6(SocketAddrV6::new(
                address, port, flow, scope,
            )))
        }
        _ => None,
    }
}

/// The `N` bytes of `bytes` from `at`, if there are that many.
fn field<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ipv4(address: [u8; 4], port: u16) -> Vec<u8> {
        let mut bytes = vec![0; SIZE_IPV4];
        bytes[..2].copy_from_slice(&FAMILY_IPV4.to_le_bytes());
        bytes[2..4].copy_from_slice(&port.to_be_bytes());
        bytes[4..8].copy_from_slice(&address);
        bytes
    }

    fn ipv6(address: Ipv6Addr, port: u16, scope: u32) -> Vec<u8> {
        let mut bytes = vec![0; SIZE_IPV6];
        bytes[..2].copy_from_slice(&FAMILY_IPV6.to_le_bytes());
        bytes[2..4].copy_from_slice(&port.to_be_bytes());
        bytes[8..24].copy_from_slice(&address.octets());
        bytes[24..28].copy_from_slice(&scope.to_le_bytes());
        bytes
    }

    #[test]
    fn an_ipv4_sockaddr_is_read() {
        assert_eq!(
            destination(&ipv4([192, 168, 1, 1], 443)),
            Some("192.168.1.1:443".parse().unwrap())
        );
    }

    #[test]
    fn an_ipv6_sockaddr_is_read_with_its_scope() {
        let address: Ipv6Addr = "fe80::1".parse().unwrap();
        assert_eq!(
            destination(&ipv6(address, 8443, 7)),
            Some(SocketAddr::V6(SocketAddrV6::new(address, 8443, 0, 7)))
        );
    }

    #[test]
    fn a_short_sockaddr_is_no_address() {
        let whole = ipv4([8, 8, 8, 8], 443);
        for length in 0..SIZE_IPV4 {
            assert_eq!(destination(&whole[..length]), None, "{length} bytes");
        }
        let whole = ipv6(Ipv6Addr::LOCALHOST, 443, 0);
        for length in 0..SIZE_IPV6 {
            assert_eq!(destination(&whole[..length]), None, "{length} bytes");
        }
    }

    #[test]
    fn another_family_is_no_address() {
        let mut bytes = ipv4([8, 8, 8, 8], 443);
        // Linux's AF_INET6, Winsock's AF_UNIX, AF_UNSPEC: none of them is read.
        for family in [10_u16, 1, 0] {
            bytes[..2].copy_from_slice(&family.to_le_bytes());
            assert_eq!(destination(&bytes), None, "family {family}");
        }
    }
}
