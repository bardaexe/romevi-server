// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The condition against a fake body: applied, applied again, undone, a new ped, the driven
//! vehicle frozen and let go, a new session, and the cuffs.

use std::time::Instant;

use romevi_session::entity::player_flag::{CUFFED, FROZEN, INVINCIBLE};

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
    cuffs: Vec<(u128, bool)>,
    /// What the game says of the cuffs when asked; `None`: it does not say.
    wears: Option<bool>,
    /// How often the game was asked about the cuffs.
    asked: usize,
}

impl Body for Fake {
    fn invincible(&mut self, ped: u128, on: bool) {
        self.invincible.push((ped, on));
    }

    fn freeze(&mut self, entity: u128, on: bool) {
        self.frozen.push((entity, on));
    }

    fn cuffed(&mut self, _ped: u128) -> Option<bool> {
        self.asked += 1;
        self.wears
    }

    fn cuff(&mut self, ped: u128, on: bool) {
        self.cuffs.push((ped, on));
        self.wears = self.wears.map(|_| on);
    }
}

fn on_foot(ped: u128) -> Here {
    Here {
        ped: Some(ped),
        ..Here::default()
    }
}

fn dead(ped: u128) -> Here {
    Here {
        dead: true,
        ..on_foot(ped)
    }
}

fn driving(car: u128) -> Here {
    Here {
        ped: Some(PED),
        driven: Some(car),
        ..Here::default()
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

#[test]
fn cuffs_go_on_once_on_a_new_ped_and_again_only_when_the_game_says_they_came_off() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    fake.wears = Some(false);
    kept.told(CUFFED);
    kept.frame(&mut fake, on_foot(PED), now);
    assert_eq!(fake.cuffs, [(PED, true)]);
    // Not asked before the next check, and left on while the game says they are on.
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY / 2);
    assert_eq!(fake.asked, 0);
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY);
    assert_eq!(fake.cuffs.len(), 1);
    assert_eq!(fake.asked, 1);
    // The game took them off on its own: on again at the next check.
    fake.wears = Some(false);
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY * 2);
    assert_eq!(fake.cuffs, [(PED, true), (PED, true)]);
}

#[test]
fn cuffs_are_left_alone_when_the_game_does_not_say() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    kept.told(CUFFED);
    kept.frame(&mut fake, on_foot(PED), now);
    for check in 1..4 {
        kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY * check);
    }
    assert_eq!(fake.cuffs, [(PED, true)]);
}

#[test]
fn a_dead_player_is_cuffed_once_they_are_up_and_a_new_ped_at_once() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    fake.wears = Some(false);
    kept.told(CUFFED);
    kept.frame(&mut fake, dead(PED), now);
    kept.frame(&mut fake, dead(PED), now + CHECK_EVERY);
    assert!(fake.cuffs.is_empty());
    // A respawn's new ped: at once, before the next check.
    kept.frame(
        &mut fake,
        on_foot(NEW_PED),
        now + CHECK_EVERY + CHECK_EVERY / 4,
    );
    assert_eq!(fake.cuffs, [(NEW_PED, true)]);
}

#[test]
fn cuffs_come_off_once_and_only_from_the_ped_this_game_cuffed() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    fake.wears = Some(false);
    kept.told(CUFFED);
    kept.frame(&mut fake, on_foot(PED), now);
    kept.told(0);
    kept.frame(&mut fake, on_foot(PED), now);
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY * 2);
    assert_eq!(fake.cuffs, [(PED, true), (PED, false)]);
    // Cuffed on one ped, let go on another: the other is not touched.
    kept.told(CUFFED);
    kept.frame(&mut fake, on_foot(PED), now + CHECK_EVERY * 3);
    kept.told(0);
    kept.frame(&mut fake, on_foot(NEW_PED), now + CHECK_EVERY * 3);
    assert_eq!(fake.cuffs.last(), Some(&(PED, true)));
    // Cuffs nobody here put on stay as the game has them.
    let (mut kept, mut fake) = (Kept::default(), Fake::default());
    kept.told(0);
    kept.frame(&mut fake, on_foot(PED), now);
    assert!(fake.cuffs.is_empty());
}

#[test]
fn an_unknown_bit_is_dropped_and_leaving_takes_the_cuffs_off() {
    let (mut kept, mut fake, now) = (Kept::default(), Fake::default(), Instant::now());
    /// The bit no condition uses (a ped's task ended).
    const UNUSED: u8 = 1 << 2;
    kept.told(UNUSED);
    kept.frame(&mut fake, on_foot(PED), now);
    assert!(fake.cuffs.is_empty() && fake.invincible.is_empty() && fake.frozen.is_empty());
    assert!(!kept.cuffs());
    kept.told(CUFFED);
    assert!(kept.cuffs());
    kept.frame(&mut fake, on_foot(PED), now);
    assert!(kept.holds());
    // Leaving: the server's word is cleared, and what this game put on comes off.
    kept.told(0);
    kept.frame(&mut fake, on_foot(PED), now);
    assert_eq!(fake.cuffs, [(PED, true), (PED, false)]);
    assert!(!kept.holds());
}
