// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Supported set values and their boundary validation. Values are never logged.
use super::Settings;
use anyhow::{Context, bail};

impl Settings {
    pub(super) fn setting(&mut self, key: &str, value: &str) -> anyhow::Result<()> {
        match key {
            // The shared world's population left with protocol 12: an old server.cfg still starts.
            "world_population" => warn!(
                "setting",
                "server.cfg: world_population is no longer used (the shared world's population was removed); remove the line"
            ),
            "world_weather" => {
                self.world_weather = Some(value.parse().context("invalid weather hash")?)
            }
            "voice_radius" => {
                let radius: f32 = value.parse().context("invalid voice radius")?;
                if !radius.is_finite() || !(1.0..=100.0).contains(&radius) {
                    bail!("voice radius must be 1 to 100 metres");
                }
                self.voice_radius = Some(radius);
            }
            // Empty: no key yet; the server does not start without one.
            "license_key" if value.is_empty() => self.license_key = None,
            "license_key" => {
                if !value.starts_with("romevi_sk_") || value.len() > 96 {
                    bail!("license_key must be the key from the portal (romevi_sk_...)");
                }
                self.license_key = Some(value.to_owned());
            }
            "sv_description" | "sv_tags" | "sv_region" | "sv_icon" | "sv_banner" => {
                super::moved_to_portal(key)
            }
            "verbosity" => {
                let level = crate::log::Level::parse(value)
                    .context("verbosity is error, warn, info, debug or trace")?;
                crate::log::set_level(level);
            }
            // The central host's (a server list for others, and the launcher's and the game's
            // downloads) left: the portal does all of it. An old server.cfg still starts.
            "master_directory" | "launcher_files" | "game_files" | "directory_endpoint" => warn!(
                "setting",
                "server.cfg: {key} was removed (the portal runs the server list and the downloads now); remove the line"
            ),
            // Settings older servers had; set elsewhere now, so a line for them is a mistake.
            "portal_url"
            | "public_game_port"
            | "resources_path"
            | "require_launcher"
            | "accounts_database"
            | "script_database"
            | "world_database"
            | "game_mode"
            | "story_host_profiles" => {
                bail!("{key} is no longer a server.cfg setting; see server.cfg.example")
            }
            // The shared world's own: checked here, kept as variables (resources read them too).
            _ if world_setting(key).is_some() => {
                check_world_setting(key, value)?;
                self.convars.retain(|(k, _)| k != key);
                self.convars.push((key.to_owned(), value.trim().to_owned()));
            }
            // Anything else is a variable for resources (Server.GetSetting). Values are never logged.
            _ => {
                if !(1..=64).contains(&key.len())
                    || !key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
                {
                    bail!("a variable's name is up to 64 letters, digits, _ - . or :");
                }
                if value.len() > 1024 || value.chars().any(char::is_control) {
                    bail!("a variable's value is up to 1024 characters on one line");
                }
                if self.convars.len() >= 256 && !self.convars.iter().any(|(k, _)| k == key) {
                    bail!("at most 256 variables");
                }
                self.convars.retain(|(k, _)| k != key);
                self.convars.push((key.to_owned(), value.to_owned()));
            }
        }
        Ok(())
    }
}

/// What a shared-world setting takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Takes {
    /// A number from the first to the second, decimals allowed.
    Number(f64, f64, &'static str),
    /// A whole number from the first to the second.
    Whole(u64, u64, &'static str),
    /// `on` or `off` (also `1`/`0`, `true`/`false`, `yes`/`no`).
    Switch,
}

/// The shared world's settings (phases 0 to 5): `set <name> <value>` in server.cfg or on the
/// console. Each is read when it is used, so a change on the console counts at once. Their
/// defaults are in docs/HOSTING.md (Settings).
pub(crate) const WORLD_SETTINGS: &[(&str, Takes)] = &[
    ("population_crowd", Takes::Number(0.0, 1.5, "")),
    ("population_traffic", Takes::Number(0.0, 1.5, "")),
    ("telemetry", Takes::Switch),
    ("hit_rewind_ms", Takes::Whole(0, 1000, " milliseconds")),
    (
        "vehicle_abandon_seconds",
        Takes::Whole(0, 604_800, " seconds"),
    ),
    (
        "ped_dead_remove_seconds",
        Takes::Whole(0, 604_800, " seconds"),
    ),
    (
        "routing_bucket_idle_seconds",
        Takes::Whole(0, 604_800, " seconds"),
    ),
    (
        "resource_entity_limit",
        Takes::Whole(0, crate::entities::MAX_ENTITIES as u64, ""),
    ),
    (
        "resource_ped_limit",
        Takes::Whole(0, crate::entities::MAX_ENTITIES as u64, ""),
    ),
    ("street_cell_peds", Takes::Whole(0, 64, "")),
    ("street_cell_vehicles", Takes::Whole(0, 64, "")),
    ("street_player_peds", Takes::Whole(0, 256, "")),
    ("street_player_vehicles", Takes::Whole(0, 256, "")),
    // The map and the places in every game (`crate::features`).
    ("map_revealed", Takes::Switch),
    ("map_idle_entry", Takes::Switch),
    ("gun_shops", Takes::Switch),
    ("clothing_shops", Takes::Switch),
    ("barbers", Takes::Switch),
    ("tattoo_shops", Takes::Switch),
    ("pawn_shops", Takes::Switch),
    ("jewelry_stores", Takes::Switch),
    ("convenience_stores", Takes::Switch),
    ("liquor_stores", Takes::Switch),
    ("restaurants", Takes::Switch),
    ("bars", Takes::Switch),
    ("mod_shops", Takes::Switch),
    ("pay_and_spray", Takes::Switch),
    ("car_washes", Takes::Switch),
    ("gas_stations", Takes::Switch),
    ("clubs", Takes::Switch),
    ("banks", Takes::Switch),
    ("atms", Takes::Switch),
    ("safehouses", Takes::Switch),
    ("garages", Takes::Switch),
    ("real_estate", Takes::Switch),
    ("activities", Takes::Switch),
    ("world_events", Takes::Switch),
    // Money (`crate::money`): what a new account starts with, and whether the game's own counts.
    (
        "money_start_cash",
        Takes::Whole(0, crate::money::MAX as u64, ""),
    ),
    (
        "money_start_bank",
        Takes::Whole(0, crate::money::MAX as u64, ""),
    ),
    ("money_from_game", Takes::Switch),
    (
        "interaction_limit",
        Takes::Whole(0, crate::ui::MAX_LIMIT as u64, ""),
    ),
    (
        "interaction_resource_limit",
        Takes::Whole(0, crate::ui::MAX_LIMIT as u64, ""),
    ),
];

/// What shared-world setting `name` takes, if it is one.
pub(crate) fn world_setting(name: &str) -> Option<Takes> {
    WORLD_SETTINGS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, takes)| *takes)
}

/// Whether `value` is one shared-world setting `name` takes; the error says what it takes.
/// Anything that is not such a setting passes.
pub(crate) fn check_world_setting(name: &str, value: &str) -> anyhow::Result<()> {
    let value = value.trim();
    match world_setting(name) {
        None => Ok(()),
        Some(Takes::Number(low, high, unit)) => match value.parse::<f64>() {
            Ok(n) if n.is_finite() && (low..=high).contains(&n) => Ok(()),
            _ => bail!("{name} must be {low} to {high}{unit}"),
        },
        Some(Takes::Whole(low, high, unit)) => match value.parse::<u64>() {
            Ok(n) if (low..=high).contains(&n) => Ok(()),
            _ => bail!("{name} must be a whole number, {low} to {high}{unit}"),
        },
        Some(Takes::Switch) => {
            if switch(value).is_some() {
                Ok(())
            } else {
                bail!("{name} must be on or off")
            }
        }
    }
}

/// `on`/`off` and their other spellings.
pub(crate) fn switch(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}
