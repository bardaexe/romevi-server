// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the owner set for money.
use std::collections::BTreeMap;

use super::{Balances, MAX};
use crate::config::{Setting, Takes, Value};

/// What a new account starts with when the owner sets nothing.
const DEFAULT_START: i64 = 0;
/// Whether the game's own money counts when the owner sets nothing.
const DEFAULT_FROM_GAME: bool = true;
/// Whether the server keeps money when the owner sets nothing.
const DEFAULT_ENABLED: bool = true;

/// The settings of money.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "money_start_cash",
        Takes::Whole(0, MAX as u64, ""),
        Value::Whole(DEFAULT_START as u64),
        module_path!(),
    ),
    Setting::live(
        "money_start_bank",
        Takes::Whole(0, MAX as u64, ""),
        Value::Whole(DEFAULT_START as u64),
        module_path!(),
    ),
    Setting::live(
        "money_from_game",
        Takes::Switch,
        Value::Switch(DEFAULT_FROM_GAME),
        module_path!(),
    ),
    Setting::live(
        "money_enabled",
        Takes::Switch,
        Value::Switch(DEFAULT_ENABLED),
        module_path!(),
    ),
];

/// Whether the server keeps money (`set money_enabled`): off, every balance is left as it is
/// in the database, no change is made or heard, and the game's money HUD is off.
fn enabled(convars: &BTreeMap<String, String>) -> bool {
    convars
        .get("money_enabled")
        .and_then(|value| crate::config::switch(value))
        .unwrap_or(DEFAULT_ENABLED)
}

/// What the owner set (`set money_start_cash`, `money_start_bank`, `money_from_game`,
/// `money_enabled`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    /// What an account the server sees for the first time starts with.
    pub start: Balances,
    /// Whether money the game itself hands out counts.
    pub from_game: bool,
    /// Whether the server keeps money at all ([`enabled`]).
    pub enabled: bool,
}

impl Settings {
    pub(crate) fn from_convars(convars: &BTreeMap<String, String>) -> Self {
        let start = |name: &str| {
            convars
                .get(name)
                .and_then(|value| value.trim().parse::<i64>().ok())
                .filter(|value| (0..=MAX).contains(value))
                .unwrap_or(DEFAULT_START)
        };
        Self {
            start: Balances {
                cash: start("money_start_cash"),
                bank: start("money_start_bank"),
            },
            from_game: convars
                .get("money_from_game")
                .and_then(|value| crate::config::switch(value))
                .unwrap_or(DEFAULT_FROM_GAME),
            enabled: enabled(convars),
        }
    }
}
