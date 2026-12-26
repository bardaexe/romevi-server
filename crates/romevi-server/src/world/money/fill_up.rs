// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a fill-up at one of the game's gas stations costs: the litres it took times the owner's
//! price (`fuel_price`). Every number is the server's own: how full the tank was, what it takes and
//! the price. What becomes of the tank is the vehicles' rules (`world::rules::vehicles`).
use std::time::Instant;

use romevi_session::fuel::fuel_level;

use super::{Change, MAX};

/// The least a fill-up costs where fuel has a price, in dollars.
const LEAST: i64 = 1;

/// One fill-up at a gas station: the levels in steps of the views
/// (`romevi_session::fuel::FUEL_STEPS`), the price in whole dollars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FillUp {
    pub vehicle: u32,
    /// What the server held.
    pub from: u8,
    pub to: u8,
    pub cost: i64,
    /// When it was reported: the server knows it by this until it is settled.
    pub asked: Instant,
}

/// What it costs to fill a tank of `litres` from `from` to `to` at `price` dollars a litre.
pub(crate) fn cost(litres: u16, (from, to): (u8, u8), price: f64) -> i64 {
    let rise = f64::from(fuel_level(to)) - f64::from(fuel_level(from));
    let dollars = f64::from(litres) * rise * price;
    if dollars > 0.0 {
        (dollars.round() as i64).clamp(LEAST, MAX)
    } else {
        0
    }
}

impl FillUp {
    /// The change that pays it; none when it is free.
    pub(crate) fn payment(&self) -> Option<Change> {
        (self.cost > 0).then_some(Change::Pay(self.cost))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::money::{Balances, Refusal};

    #[test]
    fn a_fill_up_costs_its_litres_at_the_owner_s_price() {
        const FULL: u8 = romevi_session::fuel::FUEL_STEPS;
        const HALF: u8 = FULL / 2;
        assert_eq!(cost(50, (0, FULL), 1.0), 50);
        assert_eq!(cost(50, (HALF, FULL), 1.0), 25);
        assert_eq!(cost(500, (HALF, FULL), 1.5), 375);
        assert_eq!(cost(15, (FULL - 1, FULL), 1.0), LEAST, "never nothing");
        assert_eq!(cost(50, (0, FULL), 0.0), 0, "the owner's fuel is free");
    }

    #[test]
    fn a_price_is_paid_in_cash_then_from_the_bank_whole_or_not_at_all() {
        let had = Balances {
            cash: 10,
            bank: 100,
        };
        let pay = |cost| {
            let fill = FillUp {
                vehicle: 1,
                from: 0,
                to: 200,
                cost,
                asked: Instant::now(),
            };
            fill.payment().map(|change| change.apply(had))
        };
        assert_eq!(pay(0), None, "free");
        assert_eq!(pay(4), Some(Ok(Balances { cash: 6, bank: 100 })));
        assert_eq!(pay(40), Some(Ok(Balances { cash: 0, bank: 70 })));
        assert_eq!(pay(110), Some(Ok(Balances { cash: 0, bank: 0 })));
        assert_eq!(pay(111), Some(Err(Refusal::NotEnough)));
        assert_eq!(Change::Pay(-1).apply(had), Err(Refusal::Invalid));
    }
}
