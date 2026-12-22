// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A reported fill-up, the world's rules alone.
use std::time::Instant;

use romevi_session::order::Tank;
use romevi_session::{Order, PlayerId};

use crate::world::money::{Balances, Change, FillUp, Refusal};

use super::state_tests::{car, member, world};

/// The player whose game simulates the tests' car, and another.
const DRIVER_ID: u64 = 1;
const OTHER_ID: u64 = 2;

fn fill(vehicle: u32, (from, to): (f32, f32), (cash, bank): (i64, i64)) -> FillUp {
    FillUp {
        vehicle,
        from,
        to,
        price: Balances { cash, bank },
    }
}

#[test]
fn only_the_simulating_game_reports_a_tank_that_rose() {
    let mut world = world(Instant::now());
    let car = car(&mut world).get();
    let good = fill(car, (0.25, 1.0), (40, 0));
    assert!(world.may_fill(&member(DRIVER_ID), &good));
    assert!(!world.may_fill(&member(OTHER_ID), &good), "another's car");
    for bad in [
        fill(car, (0.5, 0.5), (40, 0)),
        fill(car, (0.5, 0.2), (40, 0)),
        fill(car, (0.5, 1.5), (40, 0)),
        fill(car, (-0.5, 1.0), (40, 0)),
        fill(car, (f32::NAN, 1.0), (40, 0)),
        fill(car, (0.5, f32::NAN), (40, 0)),
        fill(car, (0.5, 1.0), (-40, 0)),
        fill(car, (0.5, 1.0), (0, -1)),
        fill(car + 1, (0.5, 1.0), (40, 0)),
    ] {
        assert!(!world.may_fill(&member(DRIVER_ID), &bad), "{bad:?}");
    }
}

#[test]
fn a_price_from_both_balances_is_paid_whole_or_not_at_all() {
    let had = Balances {
        cash: 10,
        bank: 100,
    };
    let pay = |price| fill(1, (0.0, 1.0), price).payment();
    assert_eq!(pay((0, 0)), None, "free");
    let both = pay((10, 30)).unwrap();
    assert_eq!(both.apply(had), Ok(Balances { cash: 0, bank: 70 }));
    let short = pay((11, 30)).unwrap();
    assert_eq!(short.apply(had), Err(Refusal::NotEnough));
    let odd = Change::Pay(Balances { cash: -1, bank: 0 });
    assert_eq!(odd.apply(had), Err(Refusal::Invalid));
}

#[test]
fn a_refused_one_gives_the_tank_its_old_level_in_that_game_alone() {
    let driver = PlayerId::new(DRIVER_ID);
    let level_after = |from: f32| {
        let decisions = fill(7, (from, 1.0), (40, 0)).taken_back(driver);
        let [(to, Order::Tank(Tank { entity: 7, level }))] = decisions.orders.as_slice() else {
            panic!("one order to the driver: {:?}", decisions.orders);
        };
        assert_eq!(*to, driver);
        *level
    };
    assert_eq!(level_after(0.25), 0.25);
    assert_eq!(level_after(9.0), 1.0, "never more than a tank");
    assert_eq!(level_after(f32::NAN), 0.0);
}
