// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `players.shared_addresses` in server.toml: the addresses of a proxy or a DDoS protection service that forwards
//! players from its own addresses. Each listed address carries many players, so it may hold as
//! many connections as the server's slots need (two for each slot and room for those joining,
//! [`connections_for`]) and open them as fast, in place of the limit per address
//! (`players.connections_per_address`). Every other address keeps that limit. Up to
//! [`MAX_SHARED`] addresses or networks, none wider than [`WIDEST_IPV4`] / [`WIDEST_IPV6`], so
//! a typo cannot lift the limit for the whole internet. Read at start; the numbers follow
//! `server.max_players` when it changes on the console.
use romevi_quic::Network;
use std::net::IpAddr;

use crate::app::Hub;
use crate::config::{Setting, Takes, Value, place};
use crate::net::connection::SPARE_CONNECTIONS;

/// The setting's name.
pub(crate) const NAME: &str = "sv_shared_addresses";
/// The same in server.toml, as the errors name it.
const KEY: &str = "players.shared_addresses";

/// The settings of the shared addresses: read at start.
pub(crate) const SETTINGS: &[Setting] = &[Setting::start(
    NAME,
    place("players", "shared_addresses"),
    Takes::List { most: MAX_SHARED },
    Value::Unset,
    module_path!(),
)];

/// The most addresses or networks the setting lists.
pub(crate) const MAX_SHARED: usize = 16;
/// The widest IPv4 network taken: a /16 (65,536 addresses).
pub(crate) const WIDEST_IPV4: u8 = 16;
/// The widest IPv6 network taken: a /32 (what one provider is given, RFC 6177).
pub(crate) const WIDEST_IPV6: u8 = 32;

/// The networks server.toml lists (none when the setting is not set); a value the setting does
/// not take is an error that says what it takes.
pub(crate) fn read(variables: &[(String, String)]) -> Result<Vec<Network>, String> {
    variables
        .iter()
        .rev()
        .find(|(key, _)| key == NAME)
        .map_or(Ok(Vec::new()), |(_, value)| parse(value))
}

/// The networks of a value: addresses (`203.0.113.7`) and networks (`198.51.100.0/24`,
/// `2001:db8:5::/48`) separated by spaces.
pub(crate) fn parse(value: &str) -> Result<Vec<Network>, String> {
    let entries: Vec<&str> = value.split_whitespace().collect();
    if entries.len() > MAX_SHARED {
        return Err(format!(
            "{KEY} lists at most {MAX_SHARED} addresses or networks, not {}",
            entries.len()
        ));
    }
    entries.into_iter().map(network).collect()
}

/// One entry: an address alone, or a network no wider than the widest taken.
fn network(entry: &str) -> Result<Network, String> {
    let unreadable = || {
        format!("{KEY}: `{entry}` is not an address (203.0.113.7) or a network (198.51.100.0/24)")
    };
    let (address, prefix) = match entry.split_once('/') {
        Some((address, prefix)) => (address, Some(prefix)),
        None => (entry, None),
    };
    let address: IpAddr = address.parse().map_err(|_| unreadable())?;
    let network = match prefix {
        None => Network::single(address),
        Some(prefix) => {
            let prefix = prefix.parse().map_err(|_| unreadable())?;
            Network::new(address, prefix).ok_or_else(unreadable)?
        }
    };
    let widest = if network.address().is_ipv4() {
        WIDEST_IPV4
    } else {
        WIDEST_IPV6
    };
    if network.prefix() < widest {
        return Err(format!(
            "{KEY}: `{entry}` is wider than a /{widest}; list the service's own addresses or networks"
        ));
    }
    Ok(network)
}

/// The connections one shared address may hold when the server has `slots`: a game's and a
/// launcher's for each slot, and [`SPARE_CONNECTIONS`] for those joining.
pub(crate) fn connections_for(slots: usize) -> usize {
    2 * slots + SPARE_CONNECTIONS
}

impl Hub {
    /// The server has `slots` now: a shared address may hold [`connections_for`] them. Nothing
    /// changes for the other addresses, nor while no shared address is listed.
    pub(crate) fn follow_slots(&self, slots: usize) {
        self.endpoint.limit_shared_addresses(connections_for(slots));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::connection::MOST_CONNECTIONS;

    #[test]
    fn addresses_and_networks_are_read_in_canonical_form() {
        let listed = parse(" 203.0.113.7 198.51.100.9/24\t2001:db8:5::1/48 ::ffff:192.0.2.1 ")
            .expect("taken");
        let shown: Vec<String> = listed.iter().map(ToString::to_string).collect();
        assert_eq!(
            shown,
            [
                "203.0.113.7/32",
                "198.51.100.0/24",
                "2001:db8:5::/48",
                "192.0.2.1/32"
            ]
        );
        assert_eq!(read(&[]), Ok(Vec::new()));
        let variables = [(NAME.to_owned(), "203.0.113.7".to_owned())];
        assert_eq!(read(&variables).unwrap().len(), 1);
    }

    #[test]
    fn too_many_too_wide_or_unreadable_entries_are_refused() {
        let seventeen: Vec<String> = (1..=MAX_SHARED + 1)
            .map(|last| format!("203.0.113.{last}"))
            .collect();
        assert!(parse(&seventeen[..MAX_SHARED].join(" ")).is_ok());
        let error = parse(&seventeen.join(" ")).unwrap_err();
        assert!(error.contains("at most 16"), "{error}");
        for wide in ["10.0.0.0/8", "0.0.0.0/0", "::/0", "2001:db8::/31"] {
            let error = parse(wide).unwrap_err();
            assert!(error.contains("wider than"), "{wide}: {error}");
        }
        assert!(parse("198.51.0.0/16 2001:db8::/32").is_ok());
        for junk in [
            "proxy.example",
            "203.0.113.7/33",
            "203.0.113.7/",
            "/24",
            "1.2.3",
        ] {
            let error = parse(junk).unwrap_err();
            assert!(error.contains("is not an address"), "{junk}: {error}");
        }
    }

    #[test]
    fn a_shared_address_holds_every_slot_s_connections() {
        assert_eq!(connections_for(2048), MOST_CONNECTIONS);
        assert_eq!(connections_for(8), 80);
    }
}
