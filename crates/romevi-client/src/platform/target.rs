// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server this game plays on, and the values the launcher gives for it: its address
//! (`ROMEVI_SERVER`), its world (`ROMEVI_SERVER_WORLD`), whether the player allows telemetry
//! (`ROMEVI_TELEMETRY`) and whether voice starts on (`ROMEVI_PROXIMITY_VOICE`). They come from
//! the environment the game was started with, and a switch to another server replaces them
//! ([`switch_to`]); everything that reads them goes through here.

use std::sync::Mutex;

use crate::platform::settings;

/// The server and its values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Target {
    /// `host:port`.
    pub(crate) server: Option<String>,
    /// The server's world (32 hex), when the launcher names one.
    pub(crate) world: Option<String>,
    /// The player's telemetry choice as the launcher wrote it (`0` declines).
    pub(crate) telemetry: Option<String>,
    /// Whether voice is on as the session starts.
    pub(crate) proximity_voice: bool,
}

/// The values of [`TELEMETRY`] the launcher writes.
const ALLOWED: &str = "1";
const DECLINED: &str = "0";

/// The launcher's variable with the player's choice when the game started: `0` when they turned
/// telemetry off in Settings › Privacy. Missing (an older launcher, which has no such setting):
/// allowed.
pub(crate) const TELEMETRY: &str = "ROMEVI_TELEMETRY";

/// None until first read: then the environment's, or a switch's.
static TARGET: Mutex<Option<Target>> = Mutex::new(None);

/// Who the server the game joined last is ([`joined`]).
static JOINED: Mutex<Option<String>> = Mutex::new(None);

/// The game joined the server at `address`, which proved to have `key` (none: one on this PC).
pub(crate) fn joined(address: std::net::SocketAddr, key: Option<&str>) {
    let who = match key {
        Some(key) => format!("key {}", key.to_ascii_lowercase()),
        None => format!("address {address}"),
    };
    *JOINED.lock().unwrap_or_else(|e| e.into_inner()) = Some(who);
}

/// Who the server the game joined last is: the key it proved, else its address. No other server can be
/// taken for it.
pub(crate) fn known_by() -> Option<String> {
    JOINED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn from_environment() -> Target {
    Target {
        server: settings::server(),
        world: settings::server_world(),
        telemetry: settings::text(TELEMETRY),
        proximity_voice: settings::proximity_voice(),
    }
}

/// The server and its values now.
pub(crate) fn current() -> Target {
    let mut target = TARGET.lock().unwrap_or_else(|e| e.into_inner());
    target.get_or_insert_with(from_environment).clone()
}

/// The server to play on from now on (a switch).
pub(crate) fn switch_to(target: Target) {
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = Some(target);
}

/// The target of a switch the launcher gave.
pub(crate) fn of_switch(to: &crate::platform::launcher::SwitchTo) -> Target {
    Target {
        server: Some(to.address.clone()),
        world: to.world.clone(),
        telemetry: Some(if to.telemetry { ALLOWED } else { DECLINED }.to_string()),
        proximity_voice: to.proximity_voice,
    }
}

/// The server the launcher chose.
pub(crate) fn server() -> Option<String> {
    current().server
}

/// The world of the server the launcher chose, when it names one.
pub(crate) fn world() -> Option<String> {
    current().world
}

/// The player's telemetry choice, as the launcher wrote it.
pub(crate) fn telemetry() -> Option<String> {
    current().telemetry
}

/// Whether voice is on as the session starts; the launcher's live settings decide from then on.
pub(crate) fn proximity_voice() -> bool {
    current().proximity_voice
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::launcher::{SwitchTo, SwitchWay};

    #[test]
    fn a_switch_names_the_new_server_and_its_values() {
        let to = SwitchTo {
            id: 7,
            address: "203.0.113.4:46060".into(),
            world: Some("ab".repeat(16)),
            name: "B".into(),
            telemetry: false,
            proximity_voice: true,
            way: SwitchWay::InPlace,
        };
        assert_eq!(
            of_switch(&to),
            Target {
                server: Some("203.0.113.4:46060".into()),
                world: Some("ab".repeat(16)),
                telemetry: Some("0".into()),
                proximity_voice: true,
            }
        );
        assert!(crate::platform::telemetry::player_allows(
            of_switch(&SwitchTo {
                telemetry: true,
                ..to
            })
            .telemetry
            .as_deref()
        ));
    }
}
