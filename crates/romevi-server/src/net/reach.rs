// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who can reach the server, and how: its settings. Players on this PC and the home network find
//! it without the portal (`lan`); the router can be asked to forward its port (`upnp`); and
//! friends with an invite code get through a router that forwards nothing, with the portal
//! telling each side where the other is (hole punching, `romevi_link::punch`).
//!
//! - `sv_reach home`: this PC and the home network only. Not in the public list, no invites.
//! - `sv_reach friends`: also players with an invite code (`invite` on the console). Not in the
//!   public list.
//! - `sv_reach everyone` (the default): also the public list, as before.
//! - `sv_upnp on`: ask the router to forward the port (off unless the owner turns it on).
//! - `sv_stun "host:port host:port"`: the STUN servers that tell the server its address outside
//!   (two public ones when not set).
use crate::config::{Setting, Takes, Value, When};
use anyhow::bail;

/// The settings of reach: read at start, kept with the variables.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting {
        name: "sv_reach",
        takes: Takes::Text,
        default: Value::Unset,
        owner: module_path!(),
        when: When::Start,
        variable: true,
    },
    Setting {
        name: "sv_upnp",
        takes: Takes::Switch,
        default: Value::Switch(false),
        owner: module_path!(),
        when: When::Start,
        variable: true,
    },
    Setting {
        name: "sv_stun",
        takes: Takes::Text,
        default: Value::Unset,
        owner: module_path!(),
        when: When::Start,
        variable: true,
    },
];

/// The most STUN servers `sv_stun` names.
const MAX_STUN: usize = romevi_link::punch::MAX_STUN;
/// The longest `host:port` taken in `sv_stun`.
const MAX_STUN_NAME: usize = 255;

/// Who can reach the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Reach {
    /// This PC and the home network.
    Home,
    /// Also players with an invite code.
    Friends,
    /// Also the public list.
    #[default]
    Everyone,
}

impl Reach {
    /// The word server.cfg and the portal use for it.
    pub fn word(self) -> &'static str {
        match self {
            Reach::Home => "home",
            Reach::Friends => "friends",
            Reach::Everyone => "everyone",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "home" => Some(Reach::Home),
            "friends" => Some(Reach::Friends),
            "everyone" => Some(Reach::Everyone),
            _ => None,
        }
    }

    /// Whether players from outside the home network may come in through the portal: invite
    /// codes and hole punching.
    pub fn from_outside(self) -> bool {
        self != Reach::Home
    }
}

/// What server.cfg says about reach.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ReachSettings {
    pub reach: Reach,
    /// Ask the router to forward the port.
    pub upnp: bool,
    /// The STUN servers (`host:port`); empty for the default ones.
    pub stun: Vec<String>,
}

impl ReachSettings {
    /// Read from server.cfg's variables; a value that is not one of these settings' stops the
    /// start with what it takes.
    pub fn read(variables: &[(String, String)]) -> anyhow::Result<Self> {
        let value = |name: &str| {
            variables
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.trim())
        };
        let reach = match value("sv_reach") {
            None | Some("") => Reach::default(),
            Some(word) => match Reach::parse(word) {
                Some(reach) => reach,
                None => bail!("sv_reach is home, friends or everyone"),
            },
        };
        let upnp = value("sv_upnp")
            .and_then(crate::config::switch)
            .unwrap_or(false);
        let stun: Vec<String> = value("sv_stun")
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        if stun.len() > MAX_STUN
            || stun
                .iter()
                .any(|name| name.len() > MAX_STUN_NAME || !name.contains(':'))
        {
            bail!("sv_stun names up to {MAX_STUN} STUN servers as host:port, separated by spaces");
        }
        Ok(Self { reach, upnp, stun })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pairs: &[(&str, &str)]) -> anyhow::Result<ReachSettings> {
        let variables: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect();
        ReachSettings::read(&variables)
    }

    #[test]
    fn nothing_set_is_everyone_without_upnp_and_the_default_stun_servers() {
        let settings = read(&[]).unwrap();
        assert_eq!(settings.reach, Reach::Everyone);
        assert!(!settings.upnp && settings.stun.is_empty());
        assert!(settings.reach.from_outside());
    }

    #[test]
    fn each_setting_is_read_and_a_wrong_value_stops_the_start() {
        let settings = read(&[
            ("sv_reach", "Friends"),
            ("sv_upnp", "on"),
            ("sv_stun", "stun.example.net:3478  10.0.0.2:3478"),
        ])
        .unwrap();
        assert_eq!(settings.reach, Reach::Friends);
        assert_eq!(settings.reach.word(), "friends");
        assert!(settings.upnp);
        assert_eq!(settings.stun, ["stun.example.net:3478", "10.0.0.2:3478"]);
        assert!(!read(&[("sv_reach", "home")]).unwrap().reach.from_outside());
        assert!(read(&[("sv_reach", "world")]).is_err());
        assert!(read(&[("sv_stun", "no-port")]).is_err());
        assert!(read(&[("sv_stun", "a:1 b:1 c:1 d:1 e:1")]).is_err());
    }
}
