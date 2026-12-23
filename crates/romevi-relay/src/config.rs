// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! relay.toml: the relay's whole configuration. Every key is declared once, in [`KEYS`]; the
//! reader, the reference and the JSON schema read that list. A table or key it does not have, or
//! a wrong value, stops the start with its line and column. The secret's value is never repeated
//! in a message.

use crate::{flows::FlowLimits, log::Level, secret::Secret};
use anyhow::{Context, bail};
use std::{fmt::Display, fs, net::SocketAddr, path::Path};
use toml::{
    Spanned,
    de::{DeTable, DeValue},
};

/// The starter relay.toml `init` writes (its secret filled in).
pub const EXAMPLE: &str = include_str!("../../../relay.example.toml");
/// The secret's line of [`EXAMPLE`] that `init` fills in.
pub const SECRET_LINE: &str = "secret = \"\"";
/// Where players connect when relay.toml does not say.
pub const DEFAULT_PLAYERS: &str = "0.0.0.0:46060";
/// Where the game server connects when relay.toml does not say.
pub const DEFAULT_LINK: &str = "0.0.0.0:46070";
/// The longest `public` name.
const MAX_PUBLIC: usize = 255;
/// The most any limit may be set to.
pub const MAX_LIMIT: u32 = 10_000_000;

/// What a key of relay.toml takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    /// An address of this machine with a port.
    Address,
    /// A `host:port` players can reach.
    Public,
    /// The secret shared with the game server.
    Secret,
    /// A whole number from this up to [`MAX_LIMIT`].
    Limit(u32),
    /// How much the log shows.
    Level,
}

/// A key of relay.toml.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub table: &'static str,
    pub key: &'static str,
    pub takes: Takes,
    /// What it is when nothing sets it, as the file writes it; none for nothing.
    pub default: Option<&'static str>,
    /// One line: what it is for.
    pub help: &'static str,
}

/// The table of what the relay is.
const RELAY: &str = "relay";
/// The table of the flow table's limits.
const LIMITS: &str = "limits";

const fn limit(key: &'static str, least: u32, default: &'static str, help: &'static str) -> Key {
    Key {
        table: LIMITS,
        key,
        takes: Takes::Limit(least),
        default: Some(default),
        help,
    }
}

/// Every key of relay.toml, in the starter's order.
pub const KEYS: &[Key] = &[
    Key {
        table: RELAY,
        key: "players",
        takes: Takes::Address,
        default: Some("\"0.0.0.0:46060\""),
        help: "Where players connect: this machine's address and UDP port.",
    },
    Key {
        table: RELAY,
        key: "link",
        takes: Takes::Address,
        default: Some("\"0.0.0.0:46070\""),
        help: "Where the game server connects out to the relay: address and UDP port.",
    },
    Key {
        table: RELAY,
        key: "public",
        takes: Takes::Public,
        default: None,
        help: "The host:port players are sent to, when it is not this machine's own.",
    },
    Key {
        table: RELAY,
        key: "secret",
        takes: Takes::Secret,
        default: None,
        help: "The secret shared with the game server: relay_secret in its secrets.toml.",
    },
    Key {
        table: RELAY,
        key: "verbosity",
        takes: Takes::Level,
        default: Some("\"info\""),
        help: "How much the log shows.",
    },
    limit(
        "new_flows_per_second",
        1,
        "100",
        "New players' connections a second, from all addresses together.",
    ),
    limit(
        "new_flows_per_ip",
        1,
        "8",
        "New connections a second from one address (an IPv6 /64), with a burst of twice that.",
    ),
    limit(
        "flows_per_ip",
        1,
        "32",
        "Connections at once from one address; a join takes up to three.",
    ),
    limit("max_flows", 1, "8192", "Connections at once in all."),
    limit(
        "unverified_packets_per_second",
        1,
        "30",
        "Packets a second from a connection whose handshake has not finished.",
    ),
    limit(
        "packets_per_second",
        1,
        "2000",
        "Packets a second from a player who is in.",
    ),
    limit(
        "to_server_mbit",
        0,
        "0",
        "Megabits a second to the game server, all players together; 0 for no cap.",
    ),
];

/// What relay.toml sets.
#[derive(Debug)]
pub struct RelaySettings {
    /// `players`: the players' port.
    pub players: SocketAddr,
    /// `link`: the game server's link port.
    pub link: SocketAddr,
    /// `secret`: shared with the game server's `relay_secret`.
    pub secret: Secret,
    /// `public`: the players' address to list, when it is not this machine's own.
    pub public: Option<String>,
    /// `[limits]`: the flow table's.
    pub limits: FlowLimits,
    /// `verbosity`: how much the log shows.
    pub verbosity: Level,
}

impl RelaySettings {
    /// Reads relay.toml at `path`.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text)
    }

    /// Reads relay.toml's text; the error is everything wrong with it.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let mut reader = Reader {
            text,
            draft: Draft::default(),
            problems: Vec::new(),
        };
        let (table, errors) = DeTable::parse_recoverable(text);
        for error in &errors {
            let at = error.span().map_or(0, |span| span.start);
            reader.problem(at, error.message());
        }
        if errors.is_empty() {
            reader.file(table.get_ref());
        }
        if !reader.problems.is_empty() {
            bail!("{}", reader.problems.join("\n"));
        }
        reader.draft.finish()
    }
}

/// relay.toml as read so far.
struct Draft {
    players: SocketAddr,
    link: SocketAddr,
    secret: Option<Secret>,
    public: Option<String>,
    limits: FlowLimits,
    verbosity: Level,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            players: DEFAULT_PLAYERS
                .parse()
                .expect("the default players' address"),
            link: DEFAULT_LINK.parse().expect("the default link address"),
            secret: None,
            public: None,
            limits: FlowLimits::default(),
            verbosity: Level::Info,
        }
    }
}

struct Reader<'a> {
    text: &'a str,
    draft: Draft,
    problems: Vec<String>,
}

impl Reader<'_> {
    /// Something wrong at byte `at`: `relay.toml:<line>:<column>: <what>`.
    fn problem(&mut self, at: usize, what: impl Display) {
        let before = self.text.get(..at).unwrap_or(self.text);
        let line = before.matches('\n').count() + 1;
        let start = before.rfind('\n').map_or(0, |newline| newline + 1);
        let column = before[start..].chars().count() + 1;
        self.problems
            .push(format!("relay.toml:{line}:{column}: {what}"));
    }

    fn file(&mut self, root: &DeTable<'_>) {
        for (name, value) in root {
            let at = name.span().start.min(value.span().start);
            match value.get_ref() {
                DeValue::Table(table) if KEYS.iter().any(|key| key.table == name.get_ref()) => {
                    self.table(name.get_ref(), table);
                }
                _ => self.problem(
                    at,
                    format!("relay.toml has the tables [{RELAY}] and [{LIMITS}], not {name}"),
                ),
            }
        }
    }

    fn table(&mut self, name: &str, table: &DeTable<'_>) {
        for (key, value) in table {
            let known = KEYS
                .iter()
                .find(|known| known.table == name && known.key == key.get_ref());
            let Some(known) = known else {
                self.problem(key.span().start, format!("[{name}] has no key {key}"));
                continue;
            };
            if let Err(why) = self.draft.key(known, value) {
                self.problem(value.span().start, format!("{} {why:#}", known.key));
            }
        }
    }
}

impl Draft {
    /// `key` has `value`; or what it takes instead.
    fn key(&mut self, key: &Key, value: &Spanned<DeValue<'_>>) -> anyhow::Result<()> {
        let value = value.get_ref();
        match key.takes {
            Takes::Address => {
                let address = address(value)?;
                if key.key == "link" {
                    self.link = address;
                } else {
                    self.players = address;
                }
            }
            Takes::Public => self.public = public(text(value)?)?,
            Takes::Secret => {
                let secret = text(value)?;
                self.secret = match secret {
                    "" => None,
                    secret => Some(Secret::parse(secret)?),
                };
            }
            Takes::Level => {
                self.verbosity = Level::parse(text(value)?)
                    .context("takes \"error\", \"warn\", \"info\" or \"debug\"")?;
            }
            Takes::Limit(least) => *self.limit(key.key)? = number(value, least)?,
        }
        Ok(())
    }

    /// The limit `key` of `[limits]` sets.
    fn limit(&mut self, key: &str) -> anyhow::Result<&mut u32> {
        let limits = &mut self.limits;
        Ok(match key {
            "new_flows_per_second" => &mut limits.new_flows_per_second,
            "new_flows_per_ip" => &mut limits.new_flows_per_ip,
            "flows_per_ip" => &mut limits.flows_per_ip,
            "max_flows" => &mut limits.max_flows,
            "unverified_packets_per_second" => &mut limits.unverified_packets_per_second,
            "packets_per_second" => &mut limits.packets_per_second,
            "to_server_mbit" => &mut limits.to_server_mbit,
            _ => bail!("is no limit"),
        })
    }

    fn finish(self) -> anyhow::Result<RelaySettings> {
        let Some(secret) = self.secret else {
            bail!(
                "relay.toml has no secret: run `romevi-relay secret` and write it under [relay]: secret = \"romevi_rs_...\""
            );
        };
        if self.players.port() != 0 && self.players == self.link {
            bail!("players and link under [relay] must be two ports");
        }
        Ok(RelaySettings {
            players: self.players,
            link: self.link,
            secret,
            public: self.public,
            limits: self.limits,
            verbosity: self.verbosity,
        })
    }
}

fn text<'v>(value: &'v DeValue<'_>) -> anyhow::Result<&'v str> {
    value.as_str().context("takes text in quotes")
}

fn address(value: &DeValue<'_>) -> anyhow::Result<SocketAddr> {
    let address = value.as_str().and_then(|text| text.parse().ok());
    address.context("takes an address and a port in quotes, such as \"0.0.0.0:46060\"")
}

/// `public`: a `host:port` players can reach; empty for none.
fn public(value: &str) -> anyhow::Result<Option<String>> {
    if value.is_empty() {
        return Ok(None);
    }
    let valid = value.len() <= MAX_PUBLIC
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        && value.rsplit_once(':').is_some_and(|(host, port)| {
            !host.is_empty() && port.parse::<u16>().is_ok_and(|number| number > 0)
        });
    if !valid {
        bail!("takes host:port in quotes, such as \"play.example.com:46060\"");
    }
    Ok(Some(value.to_owned()))
}

fn number(value: &DeValue<'_>, least: u32) -> anyhow::Result<u32> {
    let number = value
        .as_integer()
        .and_then(|number| u32::from_str_radix(number.as_str(), number.radix()).ok());
    match number {
        Some(number) if (least..=MAX_LIMIT).contains(&number) => Ok(number),
        _ => bail!("takes a whole number from {least} to {MAX_LIMIT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

    /// `text` below a `[relay]` line and the secret.
    fn with_secret(text: &str) -> String {
        format!("[relay]\nsecret = \"{SECRET}\"\n{text}")
    }

    #[test]
    fn the_defaults_are_the_plans() {
        let settings = RelaySettings::parse(&with_secret("")).unwrap();
        assert_eq!(settings.players, DEFAULT_PLAYERS.parse().unwrap());
        assert_eq!(settings.link, DEFAULT_LINK.parse().unwrap());
        assert_eq!(settings.public, None);
        assert_eq!(settings.limits, FlowLimits::default());
        assert_eq!(settings.verbosity, Level::Info);
        assert_eq!(*settings.secret.text(), SECRET);
    }

    #[test]
    fn the_defaults_the_list_says_are_the_relay_s() {
        let mut text = with_secret("");
        for table in [RELAY, LIMITS] {
            if table == LIMITS {
                text.push_str("[limits]\n");
            }
            for key in KEYS.iter().filter(|key| key.table == table) {
                if let Some(default) = key.default {
                    text.push_str(&format!("{} = {default}\n", key.key));
                }
            }
        }
        let said = RelaySettings::parse(&text).unwrap();
        assert_eq!(said.players, DEFAULT_PLAYERS.parse().unwrap());
        assert_eq!(said.link, DEFAULT_LINK.parse().unwrap());
        assert_eq!(said.limits, FlowLimits::default());
        assert_eq!(said.verbosity, Level::Info);
    }

    #[test]
    fn the_example_reads_once_it_has_a_secret_and_shows_every_key() {
        assert_eq!(EXAMPLE.matches(SECRET_LINE).count(), 1);
        let filled = EXAMPLE.replace(SECRET_LINE, &format!("secret = \"{SECRET}\""));
        let settings = RelaySettings::parse(&filled).unwrap();
        assert_eq!(settings.limits, FlowLimits::default());
        let error = RelaySettings::parse(EXAMPLE).unwrap_err();
        assert!(format!("{error:#}").contains("has no secret"));
        for key in KEYS {
            let shown = format!("{} = ", key.key);
            let shows = |line: &str| line.trim_start_matches("# ").starts_with(&shown);
            assert!(EXAMPLE.lines().any(shows), "{}", key.key);
        }
    }

    #[test]
    fn each_key_sets_its_value() {
        let text = with_secret(
            r#"
            players = "0.0.0.0:47000" # a comment
            link = "0.0.0.0:47001"
            public = "play.example.com:47000"
            verbosity = "debug"
            [limits]
            new_flows_per_second = 50
            new_flows_per_ip = 4
            flows_per_ip = 16
            max_flows = 1_000
            unverified_packets_per_second = 20
            packets_per_second = 1500
            to_server_mbit = 100
            "#,
        );
        let settings = RelaySettings::parse(&text).unwrap();
        assert_eq!(settings.players, "0.0.0.0:47000".parse().unwrap());
        assert_eq!(settings.link, "0.0.0.0:47001".parse().unwrap());
        assert_eq!(settings.public.as_deref(), Some("play.example.com:47000"));
        assert_eq!(
            settings.limits,
            FlowLimits {
                new_flows_per_second: 50,
                new_flows_per_ip: 4,
                flows_per_ip: 16,
                max_flows: 1000,
                unverified_packets_per_second: 20,
                packets_per_second: 1500,
                to_server_mbit: 100,
            }
        );
        assert_eq!(settings.verbosity, Level::Debug);
    }

    #[test]
    fn a_wrong_value_names_its_place_and_never_the_secret() {
        let fails = |text: &str| format!("{:#}", RelaySettings::parse(text).unwrap_err());
        for (text, wanted) in [
            (
                "[limits]\nmax_flows = 0",
                "relay.toml:4:13: max_flows takes a whole number from 1 to 10000000",
            ),
            (
                "[limits]\nmax_flows = \"8\"",
                "relay.toml:4:13: max_flows takes a whole number from 1 to 10000000",
            ),
            (
                "link = \"nowhere\"",
                "relay.toml:3:8: link takes an address and a port in quotes, such as \"0.0.0.0:46060\"",
            ),
            (
                "public = \"no port\"",
                "relay.toml:3:10: public takes host:port in quotes, such as \"play.example.com:46060\"",
            ),
            (
                "max_players = 8",
                "relay.toml:3:1: [relay] has no key max_players",
            ),
            (
                "verbosity = \"loud\"",
                "relay.toml:3:13: verbosity takes \"error\", \"warn\", \"info\" or \"debug\"",
            ),
            (
                "[limit]\nmax_flows = 1",
                "relay.toml:3:1: relay.toml has the tables [relay] and [limits], not limit",
            ),
        ] {
            assert_eq!(fails(&with_secret(text)), wanted);
        }
        assert!(fails(&with_secret("link = \"0.0.0.0:46060\"")).contains("two ports"));
        // Two problems are said together.
        assert_eq!(fails(&with_secret("a = 1\nb = 2")).lines().count(), 2);
        for wrong in [
            "secret = \"hunter2hunter2\"",
            "secret = \"hunter2",
            "secret = hunter2",
        ] {
            let message = fails(&format!("[relay]\n{wrong}\n"));
            assert!(message.starts_with("relay.toml:2:"), "{message}");
            assert!(!message.contains("hunter2"), "{message}");
        }
    }
}
