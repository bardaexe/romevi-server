// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What stands between the home router and the internet, told from the router's own address
//! outside (which it says over UPnP) and the address the internet sees (STUN). A port the router
//! forwards is then not open to the internet, whatever the router says.
use std::{
    fmt,
    net::{IpAddr, Ipv4Addr},
};

use romevi_session::lan::is_home;

/// The addresses a provider gives routers behind one public address it shares among customers
/// (RFC 6598): 100.64.0.0/10.
const SHARED: (Ipv4Addr, u32) = (Ipv4Addr::new(100, 64, 0, 0), 10);

/// What helps an owner whose port cannot be opened.
pub(super) const WHAT_WORKS: &str =
    "what works is a relay of your own (docs.romevi.net/owners/relay) or a virtual network";

/// Why the router's forward does not reach the internet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Between {
    /// The provider shares one public address among its customers.
    Provider { router: IpAddr },
    /// The router is itself on another router's home network.
    AnotherRouter { router: IpAddr },
    /// The internet sees another address than the router's.
    Elsewhere { router: IpAddr, seen: IpAddr },
}

impl Between {
    /// What stands there, from the router's own address outside and the one the internet sees, as
    /// far as they are known; none when nothing shows.
    pub(crate) fn of(router: Option<IpAddr>, seen: Option<IpAddr>) -> Option<Self> {
        let router = router?.to_canonical();
        if router.is_unspecified() {
            return None;
        }
        if is_shared(router) {
            return Some(Self::Provider { router });
        }
        if is_home(router) {
            return Some(Self::AnotherRouter { router });
        }
        let seen = seen?.to_canonical();
        (router.is_ipv4() == seen.is_ipv4() && router != seen)
            .then_some(Self::Elsewhere { router, seen })
    }

    /// The same in the few words of the `reach` line.
    pub(crate) fn short(self) -> &'static str {
        match self {
            Self::Provider { .. } => "behind the provider's shared address",
            Self::AnotherRouter { .. } => "behind another router",
            Self::Elsewhere { .. } => "not where the internet sees it",
        }
    }
}

impl fmt::Display for Between {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Provider { router } => write!(
                f,
                "your internet provider shares one public address among several customers (your router's own is {router}), so no port can be opened to the internet, neither by UPnP nor by hand; {WHAT_WORKS}"
            ),
            Self::AnotherRouter { router } => write!(
                f,
                "another router stands between yours and the internet (yours has {router} there): forward the UDP port on that one too, to {router}; if it is your provider's, {WHAT_WORKS}"
            ),
            Self::Elsewhere { router, seen } => write!(
                f,
                "the internet sees this server at {seen}, but your router's own address is {router}: usually an internet provider that shares one public address among customers (or a VPN on this PC), and then no port can be opened; {WHAT_WORKS}"
            ),
        }
    }
}

/// Whether `ip` is one a provider gives behind an address it shares.
fn is_shared(ip: IpAddr) -> bool {
    let (network, prefix) = SHARED;
    let host_bits = u32::BITS - prefix;
    matches!(ip, IpAddr::V4(ip) if u32::from(ip) >> host_bits == u32::from(network) >> host_bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> Option<IpAddr> {
        Some(text.parse().unwrap())
    }

    #[test]
    fn a_providers_shared_address_is_known_with_and_without_stun() {
        for router in ["100.64.0.1", "100.127.255.254"] {
            for seen in [None, ip("203.0.113.4")] {
                let between = Between::of(ip(router), seen).unwrap();
                assert_eq!(
                    between,
                    Between::Provider {
                        router: ip(router).unwrap()
                    }
                );
                let text = between.to_string();
                assert!(
                    text.contains("no port can be opened") && text.contains("relay"),
                    "{text}"
                );
            }
        }
        for beside in ["100.63.255.255", "100.128.0.0"] {
            assert_eq!(Between::of(ip(beside), None), None, "{beside}");
        }
    }

    #[test]
    fn a_router_behind_a_router_and_another_address_outside_are_told_apart() {
        let router = ip("192.168.178.20").unwrap();
        assert_eq!(
            Between::of(Some(router), ip("203.0.113.4")),
            Some(Between::AnotherRouter { router })
        );
        assert_eq!(
            Between::of(ip("198.51.100.9"), ip("203.0.113.4")),
            Some(Between::Elsewhere {
                router: ip("198.51.100.9").unwrap(),
                seen: ip("203.0.113.4").unwrap(),
            })
        );
    }

    #[test]
    fn nothing_stands_there_when_both_agree_or_nothing_shows() {
        assert_eq!(Between::of(ip("203.0.113.4"), ip("203.0.113.4")), None);
        assert_eq!(Between::of(ip("203.0.113.4"), None), None);
        assert_eq!(Between::of(None, ip("203.0.113.4")), None);
        assert_eq!(Between::of(ip("0.0.0.0"), ip("203.0.113.4")), None);
        // One speaks of IPv4 and the other of IPv6: nothing to compare.
        assert_eq!(Between::of(ip("203.0.113.4"), ip("2001:db8::4")), None);
    }
}
