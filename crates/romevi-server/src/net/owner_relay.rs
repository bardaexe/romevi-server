// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Relays the server's owner hosts: their settings, and the rules a start keeps. (Named apart
//! from `net/voice/relay.rs`, which fans voice out to listeners: another thing.)
//!
//! - `relays` (`sv_relay`): up to [`MAX_RELAYS`] relays' link ports the server connects
//!   out to from its game socket. Unset: no relay.
//! - `relay_secret` (`sv_relay_secret`): the secret shared with each relay's relay.toml. Kept by
//!   the reader like the license key: never a variable, never logged.
//! - `relay_direct = true` (`sv_relay_direct`): players from the internet may still connect to the server's own
//!   port. Off: only this PC and the home network connect directly.
use crate::config::{Setting, Takes, Value, place};
use anyhow::bail;
use romevi_relay::Secret;
use std::net::{SocketAddr, ToSocketAddrs};

/// The relays' settings: read at start. `sv_relay_secret` is declared here but taken out of
/// the variables by the reader (`config/values.rs`).
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::start(
        "sv_relay",
        place("network", "relays"),
        Takes::List { most: MAX_RELAYS },
        Value::Unset,
        module_path!(),
    ),
    Setting::start(
        "sv_relay_secret",
        place("network", "relay_secret"),
        Takes::Text,
        Value::Unset,
        module_path!(),
    )
    .secret(),
    Setting::start(
        "sv_relay_direct",
        place("network", "relay_direct"),
        Takes::Switch,
        Value::Switch(false),
        module_path!(),
    ),
];

/// The most relays `sv_relay` names.
pub const MAX_RELAYS: usize = 4;
/// The longest `host:port` taken in `sv_relay`.
const MAX_RELAY_NAME: usize = 255;

/// What server.toml says about relays.
#[derive(Clone, Debug, Default)]
pub struct RelaySettings {
    /// The relays' link addresses (`host:port`), in server.toml's order; empty for none.
    pub relays: Vec<String>,
    /// The secret shared with the relays.
    pub secret: Option<Secret>,
    /// Players from the internet may also connect directly.
    pub direct: bool,
}

impl RelaySettings {
    /// Read from server.toml's variables and the secret the reader kept; a value these settings
    /// do not take stops the start with what they take.
    pub fn read(variables: &[(String, String)], secret: Option<Secret>) -> anyhow::Result<Self> {
        let value = |name: &str| {
            variables
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.trim())
        };
        let relays: Vec<String> = value("sv_relay")
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        if relays.len() > MAX_RELAYS || relays.iter().any(|name| !host_and_port(name)) {
            bail!(
                "relays under [network] names up to {MAX_RELAYS} relays as \"host:port\" (the port of each relay's link)"
            );
        }
        if !relays.is_empty() && secret.is_none() {
            bail!(
                "relays needs relay_secret under [network] in secrets.toml: the secret `romevi-relay init` printed (the one in the relay's relay.toml)"
            );
        }
        let direct = value("sv_relay_direct")
            .and_then(crate::config::switch)
            .unwrap_or(false);
        Ok(Self {
            relays,
            secret,
            direct,
        })
    }

    /// Whether the server links to relays.
    pub fn on(&self) -> bool {
        !self.relays.is_empty()
    }

    /// Whether players from the internet still connect to the server's own port: always
    /// without relays, and with them only when `sv_relay_direct on`.
    pub fn direct_from_internet(&self) -> bool {
        !self.on() || self.direct
    }

    /// The start's rules for a server listening on `listen` (`development` for a development
    /// server): a development server takes relays on this PC only, and a server behind a relay
    /// on another machine must not listen on this PC only.
    pub fn check(&self, development: bool, listen: SocketAddr) -> anyhow::Result<()> {
        if !self.on() {
            return Ok(());
        }
        let elsewhere = self.relays.iter().any(|name| !on_this_pc(name));
        if development && elsewhere {
            bail!(
                "a development server lets in players without an account, so its relay must be on this PC: relays = [\"127.0.0.1:46070\"], or leave development out"
            );
        }
        if elsewhere && listen.ip().to_canonical().is_loopback() {
            bail!(
                "a server behind a relay on another machine must not listen on this PC only: write listen = \"0.0.0.0:{}\" under [network] in server.toml",
                listen.port()
            );
        }
        Ok(())
    }
}

/// Whether `name` is a `host:port` with a port.
fn host_and_port(name: &str) -> bool {
    name.len() <= MAX_RELAY_NAME
        && name.rsplit_once(':').is_some_and(|(host, port)| {
            !host.is_empty() && port.parse::<u16>().is_ok_and(|port| port > 0)
        })
}

/// Whether `name` is on this PC: every address it resolves to is a loopback address. A name
/// that does not resolve now counts as elsewhere.
pub(crate) fn on_this_pc(name: &str) -> bool {
    let Ok(addresses) = name.to_socket_addrs() else {
        return false;
    };
    let addresses: Vec<SocketAddr> = addresses.collect();
    !addresses.is_empty()
        && addresses
            .iter()
            .all(|address| address.ip().to_canonical().is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

    fn read(pairs: &[(&str, &str)], secret: bool) -> anyhow::Result<RelaySettings> {
        let variables: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        RelaySettings::read(&variables, secret.then(|| Secret::parse(SECRET).unwrap()))
    }

    fn listen(text: &str) -> SocketAddr {
        text.parse().unwrap()
    }

    #[test]
    fn nothing_set_is_no_relay_and_direct_joins() {
        let settings = read(&[], false).unwrap();
        assert!(!settings.on() && settings.direct_from_internet());
        settings.check(true, listen("127.0.0.1:46060")).unwrap();
    }

    #[test]
    fn each_setting_is_read_and_a_wrong_one_stops_the_start() {
        let settings = read(
            &[
                ("sv_relay", "203.0.113.5:46070  relay.example.com:46070"),
                ("sv_relay_direct", "on"),
            ],
            true,
        )
        .unwrap();
        assert_eq!(
            settings.relays,
            ["203.0.113.5:46070", "relay.example.com:46070"]
        );
        assert!(settings.on() && settings.direct && settings.direct_from_internet());
        let closed = read(&[("sv_relay", "203.0.113.5:46070")], true).unwrap();
        assert!(!closed.direct_from_internet());
        let no_secret = read(&[("sv_relay", "203.0.113.5:46070")], false).unwrap_err();
        assert!(no_secret.to_string().contains("needs relay_secret"));
        for wrong in ["no-port", "host:0", ":46070", "a:1 b:1 c:1 d:1 e:1"] {
            assert!(read(&[("sv_relay", wrong)], true).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_development_server_takes_a_relay_on_this_pc_only() {
        let local = read(&[("sv_relay", "127.0.0.1:46070")], true).unwrap();
        local.check(true, listen("127.0.0.1:46060")).unwrap();
        let far = read(&[("sv_relay", "203.0.113.5:46070")], true).unwrap();
        let error = far.check(true, listen("127.0.0.1:46060")).unwrap_err();
        assert!(error.to_string().contains("must be on this PC"));
    }

    #[test]
    fn a_relay_elsewhere_needs_a_server_others_can_reach() {
        let far = read(&[("sv_relay", "203.0.113.5:46070")], true).unwrap();
        let error = far.check(false, listen("127.0.0.1:46060")).unwrap_err();
        assert!(error.to_string().contains("listen = \"0.0.0.0:46060\""));
        far.check(false, listen("0.0.0.0:46060")).unwrap();
    }
}
