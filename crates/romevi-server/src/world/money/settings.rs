// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the owner set for money.
use std::collections::BTreeMap;

use super::{Balances, MAX};
use crate::config::{Setting, Takes, Value, place};

/// What a new account starts with when the owner sets nothing.
const DEFAULT_START: i64 = 0;
/// Whether the server keeps money when the owner sets nothing.
const DEFAULT_ENABLED: bool = true;

/// What a litre of fuel costs at the game's gas stations when the owner sets nothing, and the most
/// it may, in dollars.
const DEFAULT_FUEL_PRICE: f64 = 1.0;
const MOST_FUEL_PRICE: f64 = 1000.0;

/// The settings of money.
pub(crate) const SETTINGS: &[Setting] = &[
    Setting::live(
        "money_start_cash",
        place("money", "start_cash"),
        Takes::Whole(0, MAX as u64, ""),
        Value::Whole(DEFAULT_START as u64),
        module_path!(),
    ),
    Setting::live(
        "money_start_bank",
        place("money", "start_bank"),
        Takes::Whole(0, MAX as u64, ""),
        Value::Whole(DEFAULT_START as u64),
        module_path!(),
    ),
    Setting::live(
        FROM_GAME,
        place("money", "from_game"),
        Takes::Choice(FROM_GAME_WORDS),
        Value::Word("log"),
        module_path!(),
    ),
    Setting::live(
        "money_enabled",
        place("money", "enabled"),
        Takes::Switch,
        Value::Switch(DEFAULT_ENABLED),
        module_path!(),
    ),
    Setting::live(
        FUEL_PRICE,
        place("money", "fuel_price"),
        Takes::Number(0.0, MOST_FUEL_PRICE, ""),
        Value::Number(DEFAULT_FUEL_PRICE),
        module_path!(),
    ),
];

/// The setting of a litre's price.
const FUEL_PRICE: &str = "fuel_price";

/// The setting that says whether money the game itself hands out counts.
pub(crate) const FROM_GAME: &str = "money_from_game";
/// Its words.
const FROM_GAME_WORDS: &[&str] = &["on", "log", "spend", "off"];

/// Whether money the game itself hands out counts (`money_from_game`). What it takes, and moves
/// between cash and bank, always does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FromGame {
    /// It counts unless a resource refuses it.
    On,
    /// The same, and the log says when no resource agreed to it: what `Spend` would refuse.
    #[default]
    Log,
    /// It counts when a resource agrees to it.
    Spend,
    /// It never does, and no resource is asked.
    Off,
}

impl FromGame {
    fn parse(word: &str) -> Option<Self> {
        Some(match crate::config::choice(FROM_GAME_WORDS, word)? {
            "on" => Self::On,
            "log" => Self::Log,
            "spend" => Self::Spend,
            _ => Self::Off,
        })
    }
}

/// Whether the server keeps money (`set money_enabled`): off, every balance is left as it is
/// in the database, no change is made or heard, and the game's money HUD is off.
fn enabled(convars: &BTreeMap<String, String>) -> bool {
    convars
        .get("money_enabled")
        .and_then(|value| crate::config::switch(value))
        .unwrap_or(DEFAULT_ENABLED)
}

/// What the owner set (`set money_start_cash`, `money_start_bank`, `money_from_game`,
/// `money_enabled`, `fuel_price`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Settings {
    /// What an account the server sees for the first time starts with.
    pub start: Balances,
    /// Whether money the game itself hands out counts.
    pub from_game: FromGame,
    /// Whether the server keeps money at all ([`enabled`]).
    pub enabled: bool,
    /// What a litre of fuel costs at a gas station, in dollars.
    pub fuel_price: f64,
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
                .get(FROM_GAME)
                .and_then(|value| FromGame::parse(value))
                .unwrap_or_default(),
            enabled: enabled(convars),
            fuel_price: convars
                .get(FUEL_PRICE)
                .and_then(|value| value.trim().parse::<f64>().ok())
                .filter(|price| (0.0..=MOST_FUEL_PRICE).contains(price))
                .unwrap_or(DEFAULT_FUEL_PRICE),
        }
    }
}
