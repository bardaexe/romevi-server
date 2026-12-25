// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `players.connections_per_address` (`sv_connections_per_address` on the console): the most connections open at once from one IP address (an
//! IPv6 address counts as its /64 network). The transport refuses one more in its handshake,
//! before it costs the server a thread, and the game reads the refusal as a full server. Off
//! (0) by default: then only the transport's own limit, [`CONNECTIONS_PER_IP`], holds. This PC
//! is never counted; players who come through the owner's relays count by their own address.
use romevi_quic::CONNECTIONS_PER_IP;

use crate::config::{Setting, Takes, Value, place};

/// The setting's name.
const NAME: &str = "sv_connections_per_address";

/// The settings of the limit per address: read at start.
pub(crate) const SETTINGS: &[Setting] = &[Setting::start(
    NAME,
    place("players", "connections_per_address"),
    Takes::Whole(0, CONNECTIONS_PER_IP as u64, ""),
    Value::Whole(0),
    module_path!(),
)];

/// The limit server.toml sets, if it sets one (a value of 1 or more); none when it is off.
/// The reader has checked the value: one out of range counts as off.
pub(crate) fn read(variables: &[(String, String)]) -> Option<usize> {
    variables
        .iter()
        .rev()
        .find(|(key, _)| key == NAME)
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .filter(|limit| (1..=CONNECTIONS_PER_IP).contains(limit))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variables(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn nothing_set_or_zero_is_off() {
        assert_eq!(read(&[]), None);
        assert_eq!(read(&variables(&[(NAME, "0")])), None);
    }

    #[test]
    fn a_limit_is_read_and_the_last_line_counts() {
        assert_eq!(read(&variables(&[(NAME, "4")])), Some(4));
        assert_eq!(read(&variables(&[(NAME, "4"), (NAME, " 6 ")])), Some(6));
    }

    #[test]
    fn a_value_past_the_transport_s_limit_is_not_taken() {
        let past = (CONNECTIONS_PER_IP + 1).to_string();
        assert_eq!(read(&variables(&[(NAME, &past)])), None);
        assert!(SETTINGS[0].check(&past).is_err());
        assert!(SETTINGS[0].check("4").is_ok());
    }
}
