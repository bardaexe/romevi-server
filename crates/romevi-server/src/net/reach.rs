// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How players reach the server: its settings. Players on this PC and the home network find it
//! without the portal (`lan`); the router can be asked to forward its port (`upnp`); and when it
//! forwards nothing, players joining from the server list get through it with the portal telling
//! the server where they are (hole punching, `romevi_link::punch`).
//!
//! - `sv_upnp on`: ask the router to forward the port (off unless the owner turns it on).
//! - `sv_stun "host:port host:port"`: the STUN servers that tell the server its address outside
//!   (two public ones when not set).
use crate::config::{Setting, Takes, Value, When};
use anyhow::bail;

/// The settings of reach: read at start from the variables (not shared-world settings, which
/// change while the server runs).
pub(crate) const SETTINGS: &[Setting] = &[
    Setting {
        name: "sv_upnp",
        takes: Takes::Switch,
        default: Value::Switch(false),
        owner: module_path!(),
        when: When::Start,
        variable: false,
    },
    Setting {
        name: "sv_stun",
        takes: Takes::Text,
        default: Value::Unset,
        owner: module_path!(),
        when: When::Start,
        variable: false,
    },
];

/// The most STUN servers `sv_stun` names.
const MAX_STUN: usize = romevi_link::punch::MAX_STUN;
/// The longest `host:port` taken in `sv_stun`.
const MAX_STUN_NAME: usize = 255;

/// What server.cfg says about reach.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ReachSettings {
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
        Ok(Self { upnp, stun })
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
    fn nothing_set_is_without_upnp_and_with_the_default_stun_servers() {
        let settings = read(&[]).unwrap();
        assert!(!settings.upnp && settings.stun.is_empty());
    }

    #[test]
    fn each_setting_is_read_and_a_wrong_stun_list_stops_the_start() {
        let settings = read(&[
            ("sv_upnp", "on"),
            ("sv_stun", "stun.example.net:3478  10.0.0.2:3478"),
        ])
        .unwrap();
        assert!(settings.upnp);
        assert_eq!(settings.stun, ["stun.example.net:3478", "10.0.0.2:3478"]);
        assert!(!read(&[("sv_upnp", "maybe")]).unwrap().upnp);
        assert!(read(&[("sv_stun", "no-port")]).is_err());
        assert!(read(&[("sv_stun", "a:1 b:1 c:1 d:1 e:1")]).is_err());
    }
}
