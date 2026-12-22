// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Asking the home router to forward the server's UDP port (UPnP, as game consoles do), so an
//! owner needs neither the router's settings page nor a tunnel. Only with `sv_upnp on`: a server
//! does not open its router unless its owner says so.
//!
//! The router forwards the port for an hour at a time ([`LEASE_SECONDS`]), renewed while the
//! server runs and taken back when it stops. When another PC has the port, the next few are
//! tried, and players use the one the router gave. A forward that was there before (made by
//! hand, or by this server's last run) is used as it is and left in place.
mod mapping;
mod soap;
mod ssdp;

pub(crate) use ssdp::SEARCH_ADDRESS;

use soap::{Fault, call, tag};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    time::Duration,
};

/// How long the router keeps a forward without renewal, in seconds.
pub(crate) const LEASE_SECONDS: u32 = 3600;
/// How often a forward is renewed: well inside its lease.
pub(crate) const RENEW_EVERY: Duration = Duration::from_secs(30 * 60);
/// How long the search for a router waits for an answer.
pub(crate) const SEARCH_WAIT: Duration = Duration::from_secs(3);
/// Ports tried outside, the server's own first, when another PC has one.
const TRIES: u16 = 10;
/// What the forward is called in the router's list.
const DESCRIPTION: &str = "ROME VI server";
/// UPnP's error: the port is forwarded to someone else (WANIPConnection, table 2.4.16).
const CONFLICT: u32 = 718;
/// UPnP's error: the router only takes forwards without an end.
const ONLY_PERMANENT: u32 = 725;
/// A forward without an end: what [`ONLY_PERMANENT`] routers take.
const PERMANENT: u32 = 0;

/// A router's port-forwarding service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Router {
    /// Where its calls go (`http://<router>/...`).
    control: String,
    /// The service's type, which names its calls.
    service: String,
}

/// Why no port was forwarded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    /// No router answered: UPnP is off on it, or there is none.
    NoRouter,
    /// It answered, and would not.
    Refused(String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::NoRouter => f.write_str("no router answered (UPnP may be off on it)"),
            Problem::Refused(why) => f.write_str(why),
        }
    }
}

/// A port the router forwards to this PC.
#[derive(Clone, Debug)]
pub(crate) struct Mapping {
    /// The port players use from outside.
    pub(crate) port: u16,
    /// The router's own address outside, when it says.
    pub(crate) outside: Option<IpAddr>,
    /// This PC's address and the server's port.
    inside: (Ipv4Addr, u16),
    router: Router,
    lease: u32,
    /// It was there before: not this server's to take away.
    kept: bool,
}

/// Forwards UDP `port` of this PC, searching for the router at `search` for up to `wait`.
/// Blocks for some seconds.
pub(crate) fn open(port: u16, search: SocketAddr, wait: Duration) -> Result<Mapping, Problem> {
    let router = ssdp::find(search, wait).ok_or(Problem::NoRouter)?;
    let me = own_address(&router).ok_or(Problem::NoRouter)?;
    open_on(router, (me, port))
}

/// This PC's address toward the router: the one a socket aimed at it goes out from.
fn own_address(router: &Router) -> Option<Ipv4Addr> {
    let IpAddr::V4(router_ip) = ssdp::host_of(&router.control)? else {
        return None;
    };
    let socket = UdpSocket::bind(local_toward(router_ip.into())).ok()?;
    socket.connect((router_ip, 1)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// The local address a socket toward `peer` binds (any free port): the loopback for a peer on
/// this PC (the tests' router), which the firewall never asks about; every address otherwise.
fn local_toward(peer: IpAddr) -> (Ipv4Addr, u16) {
    if peer.is_loopback() {
        (Ipv4Addr::LOCALHOST, 0)
    } else {
        (Ipv4Addr::UNSPECIFIED, 0)
    }
}

fn open_on(router: Router, inside: (Ipv4Addr, u16)) -> Result<Mapping, Problem> {
    let outside = call(&router, "GetExternalIPAddress", &[])
        .ok()
        .and_then(|answer| tag(&answer, "NewExternalIPAddress")?.trim().parse().ok());
    let mut why = Problem::Refused("every port near the server's is forwarded elsewhere".into());
    for port in (0..TRIES).filter_map(|step| inside.1.checked_add(step)) {
        let mut mapping = Mapping {
            port,
            outside,
            inside,
            router: router.clone(),
            lease: LEASE_SECONDS,
            kept: false,
        };
        match mapping.add() {
            Ok(()) => return Ok(mapping),
            Err(Fault::Refused(Some(CONFLICT), _)) if mapping.ours_already() => {
                mapping.kept = true;
                return Ok(mapping);
            }
            Err(Fault::Refused(Some(CONFLICT), _)) => {}
            Err(fault) => {
                why = Problem::Refused(fault.to_string());
                break;
            }
        }
    }
    Err(why)
}

#[cfg(test)]
mod tests;
