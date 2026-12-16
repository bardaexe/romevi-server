// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use anyhow::{Context, bail};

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
