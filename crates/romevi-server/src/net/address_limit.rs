// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `players.connections_per_address` (`sv_connections_per_address` on the console): the most
//! connections open at once from one IP address (an IPv6 address counts as its /64 network), lower or higher than the transport's default
//! ([`romevi_quic::CONNECTIONS_PER_IP`]), up to every connection the server takes
//! ([`MOST_CONNECTIONS`]). The transport refuses one more in its handshake, before it costs the
//! server a thread, and the game reads the refusal as a full server. The handshakes an address
//! may start follow the limit, so a raised limit fills as fast as the default does. This PC is
//! never counted; players who come through the owner's relays count by their own address. When
//! the limit turns connections away, the log says so once a minute ([`refusal_note`]).
use crate::config::{Setting, Takes, Value, place};
use crate::net::connection::MOST_CONNECTIONS;

/// The setting's name.
const NAME: &str = "sv_connections_per_address";
/// The same in server.toml, as the log names it.
const KEY: &str = "players.connections_per_address";

/// The settings of the limit per address: read at start.
pub(crate) const SETTINGS: &[Setting] = &[Setting::start(
    NAME,
    place("players", "connections_per_address"),
    Takes::Whole(0, MOST_CONNECTIONS as u64, ""),
    Value::Whole(0),
    module_path!(),
)];

/// The limit server.toml sets, if it sets one (a value of 1 or more); none when it is off (0),
/// which keeps the transport's default. The reader has checked the value: one out of range
/// counts as off.
pub(crate) fn read(variables: &[(String, String)]) -> Option<usize> {
    variables
        .iter()
        .rev()
        .find(|(key, _)| key == NAME)
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .filter(|limit| (1..=MOST_CONNECTIONS).contains(limit))
}

/// The log's line when the limits per address refused connection attempts since the last look:
/// `before` and `now` are the transport's count of them then and now. None when none was.
pub(crate) fn refusal_note(before: u64, now: u64) -> Option<String> {
    let refused = now.checked_sub(before).filter(|refused| *refused > 0)?;
    let attempts = if refused == 1 { "attempt" } else { "attempts" };
    Some(format!(
        "refused {refused} connection {attempts} over the limit per address; players behind one shared address need a higher {KEY} in server.toml, and a proxy's addresses belong in players.shared_addresses"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_quic::CONNECTIONS_PER_IP;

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
    fn a_limit_above_the_default_is_taken_up_to_every_connection() {
        let raised = (CONNECTIONS_PER_IP + 1).to_string();
        assert_eq!(
            read(&variables(&[(NAME, &raised)])),
            Some(CONNECTIONS_PER_IP + 1)
        );
        let most = MOST_CONNECTIONS.to_string();
        assert_eq!(MOST_CONNECTIONS, 4160);
        assert_eq!(read(&variables(&[(NAME, &most)])), Some(MOST_CONNECTIONS));
        assert!(SETTINGS[0].check(&most).is_ok());
    }

    #[test]
    fn a_value_past_every_connection_is_not_taken() {
        let past = (MOST_CONNECTIONS + 1).to_string();
        assert_eq!(read(&variables(&[(NAME, &past)])), None);
        assert!(SETTINGS[0].check(&past).is_err());
    }

    #[test]
    fn a_refusal_is_noted_only_when_there_was_one() {
        assert_eq!(refusal_note(5, 5), None);
        assert_eq!(refusal_note(5, 4), None);
        let one = refusal_note(0, 1).unwrap();
        assert!(
            one.starts_with("refused 1 connection attempt over"),
            "{one}"
        );
        let many = refusal_note(3, 10).unwrap();
        assert!(
            many.starts_with("refused 7 connection attempts over"),
            "{many}"
        );
        assert!(many.contains(KEY));
    }
}
