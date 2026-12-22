// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! relay.cfg: the relay's whole configuration, one setting a line, in server.cfg's shape
//! (`name "value"` or `set name "value"`, `#` comments). Every setting is a line; the program
//! takes only commands. A line the reader does not know, or a wrong value, stops the start with
//! its line number. The secret's value is never repeated in a message.

use crate::{flows::FlowLimits, log::Level, secret::Secret};
use anyhow::{Context, bail};
use std::{fs, net::SocketAddr, path::Path};

/// The starter relay.cfg `init` writes (its secret line filled in).
pub const EXAMPLE: &str = include_str!("../../../relay.cfg.example");
/// The secret line of [`EXAMPLE`] that `init` fills in.
pub const SECRET_LINE: &str = "relay_secret \"\"";
/// Where players connect when relay.cfg does not say.
pub const DEFAULT_PLAYERS: &str = "0.0.0.0:46060";
/// Where the game server connects when relay.cfg does not say.
pub const DEFAULT_LINK: &str = "0.0.0.0:46070";
/// The longest `relay_public` name.
const MAX_PUBLIC: usize = 255;
/// The most any limit may be set to.
const MAX_LIMIT: u32 = 10_000_000;

/// What relay.cfg sets.
#[derive(Debug)]
pub struct RelaySettings {
    /// `endpoint_add_udp`: the players' port.
    pub players: SocketAddr,
    /// `relay_link`: the game server's link port.
    pub link: SocketAddr,
    /// `relay_secret`: shared with the game server's `sv_relay_secret`.
    pub secret: Secret,
    /// `relay_public`: the players' address to list, when it is not this machine's own.
    pub public: Option<String>,
    /// The flow table's limits.
    pub limits: FlowLimits,
    /// `verbosity`: how much the log shows.
    pub verbosity: Level,
}

impl RelaySettings {
    /// Reads relay.cfg at `path`.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| path.display().to_string())
    }

    /// Reads relay.cfg's text.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let mut settings = Draft::default();
        for (index, line) in text.lines().enumerate() {
            settings
                .line(line)
                .with_context(|| format!("line {}", index + 1))?;
        }
        settings.finish()
    }
}

/// relay.cfg as read so far.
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

impl Draft {
    fn line(&mut self, line: &str) -> anyhow::Result<()> {
        let words = words(line)?;
        let words: Vec<&str> = match words.first().map(String::as_str) {
            None => return Ok(()),
            Some("set") => words[1..].iter().map(String::as_str).collect(),
            Some(_) => words.iter().map(String::as_str).collect(),
        };
        let [name, value] = words[..] else {
            bail!("a line is a name and one value (`name \"value\"`)");
        };
        self.setting(name, value)
    }

    fn setting(&mut self, name: &str, value: &str) -> anyhow::Result<()> {
        let limits = &mut self.limits;
        match name {
            "endpoint_add_udp" => self.players = address(name, value)?,
            "relay_link" => self.link = address(name, value)?,
            "relay_secret" if value.is_empty() => self.secret = None,
            "relay_secret" => {
                self.secret = Some(Secret::parse(value).context("relay_secret")?);
            }
            "relay_public" if value.is_empty() => self.public = None,
            "relay_public" => self.public = Some(public(value)?),
            "relay_new_flows_per_second" => limits.new_flows_per_second = limit(name, value, 1)?,
            "relay_new_flows_per_ip" => limits.new_flows_per_ip = limit(name, value, 1)?,
            "relay_flows_per_ip" => limits.flows_per_ip = limit(name, value, 1)?,
            "relay_max_flows" => limits.max_flows = limit(name, value, 1)?,
            "relay_unverified_packets_per_second" => {
                limits.unverified_packets_per_second = limit(name, value, 1)?;
            }
            "relay_packets_per_second" => limits.packets_per_second = limit(name, value, 1)?,
            "relay_to_server_mbit" => limits.to_server_mbit = limit(name, value, 0)?,
            "verbosity" => {
                self.verbosity =
                    Level::parse(value).context("verbosity is error, warn, info or debug")?;
            }
            _ => bail!("relay.cfg has no setting `{name}`"),
        }
        Ok(())
    }

    fn finish(self) -> anyhow::Result<RelaySettings> {
        let Some(secret) = self.secret else {
            bail!(
                "relay.cfg has no relay_secret: run `romevi-relay secret` and set it with `relay_secret \"romevi_rs_...\"`"
            );
        };
        if self.players.port() != 0 && self.players == self.link {
            bail!("endpoint_add_udp and relay_link must be two ports");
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

/// A line's words: plain, or in double quotes; `#` outside quotes starts a comment.
fn words(line: &str) -> anyhow::Result<Vec<String>> {
    let mut words = Vec::new();
    let mut chars = line.trim().chars().peekable();
    while let Some(&next) = chars.peek() {
        match next {
            '#' => break,
            ' ' | '\t' => {
                chars.next();
            }
            '"' => {
                chars.next();
                let mut word = String::new();
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some(c) => word.push(c),
                        None => bail!("a quote that is not closed"),
                    }
                }
                words.push(word);
            }
            _ => {
                let mut word = String::new();
                while let Some(&c) = chars.peek() {
                    if c == ' ' || c == '\t' || c == '"' {
                        break;
                    }
                    word.push(c);
                    chars.next();
                }
                words.push(word);
            }
        }
    }
    Ok(words)
}

fn address(name: &str, value: &str) -> anyhow::Result<SocketAddr> {
    value
        .parse()
        .with_context(|| format!("{name} is ip:port, such as \"0.0.0.0:46060\""))
}

/// `relay_public`: a `host:port` players can reach.
fn public(value: &str) -> anyhow::Result<String> {
    let valid = value.len() <= MAX_PUBLIC
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        && value.rsplit_once(':').is_some_and(|(host, port)| {
            !host.is_empty() && port.parse::<u16>().is_ok_and(|number| number > 0)
        });
    if !valid {
        bail!("relay_public is host:port, such as \"play.example.com:46060\"");
    }
    Ok(value.to_owned())
}

fn limit(name: &str, value: &str, least: u32) -> anyhow::Result<u32> {
    match value.parse::<u32>() {
        Ok(number) if (least..=MAX_LIMIT).contains(&number) => Ok(number),
        _ => bail!("{name} is a whole number from {least} to {MAX_LIMIT}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "romevi_rs_AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

    fn with_secret(text: &str) -> String {
        format!("relay_secret \"{SECRET}\"\n{text}")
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
    fn the_example_reads_once_it_has_a_secret() {
        assert!(EXAMPLE.contains(SECRET_LINE));
        let filled = EXAMPLE.replace(SECRET_LINE, &format!("relay_secret \"{SECRET}\""));
        let settings = RelaySettings::parse(&filled).unwrap();
        assert_eq!(settings.limits, FlowLimits::default());
        let error = RelaySettings::parse(EXAMPLE).unwrap_err();
        assert!(format!("{error:#}").contains("no relay_secret"));
    }

    #[test]
    fn each_line_sets_its_value() {
        let text = with_secret(
            r#"
            # a comment
            endpoint_add_udp "0.0.0.0:47000"
            set relay_link 0.0.0.0:47001
            relay_public "play.example.com:47000"   # where players are told to go
            relay_new_flows_per_second 50
            relay_new_flows_per_ip 4
            relay_flows_per_ip 16
            relay_max_flows 1000
            relay_unverified_packets_per_second 20
            relay_packets_per_second 1500
            relay_to_server_mbit 100
            verbosity debug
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
    fn a_wrong_value_names_its_line_and_never_the_secret() {
        let fails = |text: &str| format!("{:#}", RelaySettings::parse(text).unwrap_err());
        assert!(fails(&with_secret("relay_max_flows 0")).contains("line 2"));
        assert!(fails(&with_secret("relay_max_flows lots")).contains("relay_max_flows"));
        assert!(fails(&with_secret("relay_link nowhere")).contains("relay_link is ip:port"));
        assert!(fails(&with_secret("relay_public \"no port\"")).contains("relay_public"));
        assert!(fails(&with_secret("sv_maxclients 8")).contains("no setting `sv_maxclients`"));
        assert!(fails(&with_secret("verbosity loud")).contains("verbosity"));
        assert!(fails(&with_secret("relay_link \"0.0.0.0:46060\"")).contains("two ports"));
        assert!(fails(&with_secret("relay_secret \"open")).contains("not closed"));
        let weak = "relay_secret \"hunter2hunter2\"";
        let message = fails(weak);
        assert!(message.contains("line 1") && message.contains("romevi_rs_"));
        assert!(!message.contains("hunter2"));
    }
}
