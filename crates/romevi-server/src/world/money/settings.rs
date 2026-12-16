// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the owner set for money.
use std::collections::BTreeMap;

use super::{Balances, MAX};

/// What the owner set (`set money_start_cash`, `money_start_bank`, `money_from_game`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Settings {
    /// What an account the server sees for the first time starts with.
    pub start: Balances,
    /// Whether money the game itself hands out counts.
    pub from_game: bool,
}

impl Settings {
    pub(crate) fn from_convars(convars: &BTreeMap<String, String>) -> Self {
        let start = |name: &str| {
            convars
                .get(name)
                .and_then(|value| value.trim().parse::<i64>().ok())
                .filter(|value| (0..=MAX).contains(value))
                .unwrap_or(0)
        };
        Self {
            start: Balances {
                cash: start("money_start_cash"),
                bank: start("money_start_bank"),
            },
            from_game: convars
                .get("money_from_game")
                .and_then(|value| crate::config::switch(value))
                .unwrap_or(true),
        }
    }
}
