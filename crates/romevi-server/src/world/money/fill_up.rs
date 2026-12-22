// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A fill-up at one of the game's gas stations and its price, as a change of money. What becomes
//! of the tank is the vehicles' rules (`world::rules::vehicles`).
use super::{Balances, Change};

/// A tank's levels: empty and full.
const EMPTY: f32 = 0.0;
const FULL: f32 = 1.0;

/// One fill-up at a gas station: levels are fractions of the tank, the price whole dollars of each balance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FillUp {
    pub vehicle: u32,
    pub from: f32,
    pub to: f32,
    pub price: Balances,
}

impl FillUp {
    /// Whether it is one: the tank rose, within a tank, for a price of nothing or more.
    pub(crate) fn valid(&self) -> bool {
        let level = EMPTY..=FULL;
        level.contains(&self.from)
            && level.contains(&self.to)
            && self.to > self.from
            && self.price.cash >= 0
            && self.price.bank >= 0
    }

    /// What it costs in all.
    pub(crate) fn cost(&self) -> i64 {
        self.price.cash.saturating_add(self.price.bank)
    }

    /// The change that pays it: both balances at once, or neither. None when it was free.
    pub(crate) fn payment(&self) -> Option<Change> {
        (self.cost() > 0).then_some(Change::Pay(self.price))
    }
}
