// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The condition against a fake body: applied, applied again, undone, a new ped, the driven
//! vehicle frozen and let go, a new session.

use std::time::Instant;

use romevi_session::entity::player_flag::{FROZEN, INVINCIBLE};

use super::keep::{Body, CHECK_EVERY, Here, Kept};

const PED: u128 = 0xAAAA;
const NEW_PED: u128 = 0xBBBB;
const CAR: u128 = 0xCCCC;
const OTHER_CAR: u128 = 0xDDDD;

/// What the fake game was told, in order.
#[derive(Debug, Default)]
struct Fake {
    invincible: Vec<(u128, bool)>,
    frozen: Vec<(u128, bool)>,
}

impl Body for Fake {
    fn invincible(&mut self, ped: u128, on: bool) {
        self.invincible.push((ped, on));
    }

    fn freeze(&mut self, entity: u128, on: bool) {
        self.frozen.push((entity, on));
    }
}

fn on_foot(ped: u128) -> Here {
    Here {
        ped: Some(ped),
        driven: None,
    }
}

fn driving(car: u128) -> Here {
    Here {
        ped: Some(PED),
        driven: Some(car),
    }
}

#[test]
fn nothing_is_touched_until_the_server_tells_a_condition() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    kept.frame(&mut fake, on_foot(PED), now);
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY);
    assert!(fake.invincible.is_empty() && fake.frozen.is_empty());
}

#[test]
fn a_told_condition_is_applied_at_once_again_each_check_and_undone_when_dropped() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    kept.frame(&mut fake, on_foot(PED), now);
    kept.told(INVINCIBLE | FROZEN);
    kept.frame(&mut fake, on_foot(PED), now);
    assert_eq!(fake.invincible, [(PED, true)]);
    assert_eq!(fake.frozen, [(PED, true)]);
    // Not again within the check.
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY / 2);
    assert_eq!(fake.invincible.len(), 1);
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY);
    assert_eq!(fake.invincible, [(PED, true), (PED, true)]);
    // Frozen dropped: undone once, then left alone.
    kept.told(INVINCIBLE);
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY);
    assert_eq!(fake.frozen, [(PED, true), (PED, true), (PED, false)]);
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY * 3);
    assert_eq!(fake.frozen.len(), 3);
}

#[test]
fn a_new_ped_gets_the_condition_at_once_and_the_old_one_is_left_alone() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    kept.told(INVINCIBLE);
    kept.frame(&mut fake, on_foot(PED), now);
    kept.frame(&mut fake, on_foot(NEW_PED), now + CHECK_EVERY / 4);
    assert_eq!(fake.invincible, [(PED, true), (NEW_PED, true)]);
    // Dropped: only the ped it was applied to last is undone.
    kept.told(0);
    kept.frame(&mut fake, on_foot(NEW_PED), now + CHECK_EVERY / 2);
    assert_eq!(fake.invincible.last(), Some(&(NEW_PED, false)));
    assert_eq!(fake.invincible.len(), 3);
}

#[test]
fn the_driven_vehicle_is_frozen_with_them_and_let_go_when_they_leave_its_seat() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    kept.told(FROZEN);
    kept.frame(&mut fake, driving(CAR), now);
    assert_eq!(fake.frozen, [(PED, true), (CAR, true)]);
    // Another car: the first is let go.
    kept.frame(&mut fake, driving(OTHER_CAR), now + CHECK_EVERY);
    assert_eq!(
        &fake.frozen[2..],
        [(PED, true), (CAR, false), (OTHER_CAR, true)]
    );
    // Out of the driver's seat: let go.
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY * 2);
    assert_eq!(fake.frozen.last(), Some(&(OTHER_CAR, false)));
    // Let go while driving: the car too.
    kept.frame(&mut fake, driving(CAR), now + CHECK_EVERY * 3);
    kept.told(0);
    kept.frame(&mut fake, driving(CAR), now + CHECK_EVERY * 3);
    assert_eq!(
        &fake.frozen[fake.frozen.len() - 2..],
        [(PED, false), (CAR, false)]
    );
}

#[test]
fn a_new_session_undoes_what_this_game_applied_and_forgets_nothing_it_froze() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    kept.told(INVINCIBLE | FROZEN);
    kept.frame(&mut fake, driving(CAR), now);
    // The session's clear tells nothing on.
    kept.told(0);
    kept.frame(&mut fake, driving(CAR), now);
    assert_eq!(fake.invincible.last(), Some(&(PED, false)));
    assert!(fake.frozen.ends_with(&[(PED, false), (CAR, false)]));
}
