// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Vehicle looks against a fake garage: when a look is fitted, what goes on, and when it stops.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::{ENTITY_BASE, EntityId};

use super::looks::{
    APPLIES_PER_FRAME, EARLY_FOR, Garage, Looks, MAX_PASSES, PAINT_SLOTS, WAIT_EARLY, WAIT_LATE,
};

/// The catalog: a part's slot; which parts are paints.
const BUMPER: u32 = 0x100;
const SPOILER: u32 = 0x200;
const RED_PAINT: u32 = 0x300;
const NOT_A_PAINT: u32 = 0x301;
const UNKNOWN: u32 = 0x999;
const POLICE: u32 = 0x77;
const BODY_SLOT: u32 = 0x10;
const REAR_SLOT: u32 = 0x20;

#[derive(Default)]
struct Fake {
    speed: f32,
    occupied: bool,
    siren: bool,
    /// Parts that do not stay on when fitted.
    stubborn: Vec<u32>,
    slots: BTreeMap<u32, u32>,
    calls: Vec<String>,
}

impl Fake {
    fn calls(&mut self) -> Vec<String> {
        std::mem::take(&mut self.calls)
    }
}

fn catalog(part: u32) -> Option<u32> {
    match part {
        BUMPER => Some(BODY_SLOT),
        SPOILER => Some(REAR_SLOT),
        RED_PAINT | NOT_A_PAINT => Some(PAINT_SLOTS[0]),
        _ => None,
    }
}

impl Garage for Fake {
    fn still_and_empty(&mut self, _car: u128) -> Option<(f32, bool)> {
        Some((self.speed, !self.occupied))
    }
    fn set_preset(&mut self, _car: u128, preset: u32) {
        self.calls.push(format!("preset {preset:x}"));
    }
    fn slot_of(&mut self, part: u32) -> Option<u32> {
        catalog(part)
    }
    fn is_paint(&mut self, part: u32) -> bool {
        part == RED_PAINT
    }
    fn in_slot(&mut self, _car: u128, slot: u32) -> Option<u32> {
        self.slots.get(&slot).copied()
    }
    fn fit(&mut self, _car: u128, part: u32) {
        self.calls.push(format!("fit {part:x}"));
        self.siren = false;
        if !self.stubborn.contains(&part)
            && let Some(slot) = catalog(part)
        {
            self.slots.insert(slot, part);
        }
    }
    fn remove(&mut self, _car: u128, part: u32) {
        self.calls.push(format!("remove {part:x}"));
        if let Some(slot) = catalog(part)
            && self.slots.get(&slot) == Some(&part)
        {
            self.slots.remove(&slot);
        }
    }
    fn siren(&mut self, _car: u128) -> bool {
        self.siren
    }
    fn set_siren(&mut self, _car: u128, on: bool) {
        self.siren = on;
        self.calls.push(format!("siren {on}"));
    }
}

fn vehicle(n: u32) -> EntityId {
    EntityId::new(u64::from(ENTITY_BASE + n)).unwrap()
}

/// Every vehicle has a copy, numbered as it.
fn copy(id: EntityId) -> Option<u128> {
    Some(u128::from(id.get()))
}

#[test]
fn a_look_goes_on_a_still_empty_car_version_first_vetted_and_once() {
    let (mut looks, mut garage, now) = (Looks::default(), Fake::default(), Instant::now());
    garage.siren = true;
    looks.told(
        vehicle(1),
        POLICE,
        vec![BUMPER, UNKNOWN, NOT_A_PAINT, RED_PAINT, SPOILER],
    );
    // Moving, then someone in it: it waits.
    garage.speed = 3.0;
    looks.frame(&mut garage, copy, now);
    garage.speed = 0.0;
    garage.occupied = true;
    looks.frame(&mut garage, copy, now + WAIT_EARLY);
    assert!(garage.calls().is_empty());
    garage.occupied = false;
    // Already on: left as it is.
    garage.slots.insert(REAR_SLOT, SPOILER);
    looks.frame(&mut garage, copy, now + WAIT_EARLY * 2);
    assert_eq!(
        garage.calls(),
        ["preset 77", "fit 100", "fit 300", "siren true"]
    );
    // Done: told the same again, nothing happens.
    looks.told(
        vehicle(1),
        POLICE,
        vec![BUMPER, UNKNOWN, NOT_A_PAINT, RED_PAINT, SPOILER],
    );
    looks.frame(&mut garage, copy, now + WAIT_EARLY * 3);
    assert!(garage.calls().is_empty());
    // A new copy starts over: the version and what is not on yet.
    let other = |_: EntityId| Some(5u128);
    looks.frame(&mut garage, other, now + WAIT_EARLY * 4);
    assert_eq!(garage.calls(), ["preset 77"]);
}

#[test]
fn a_part_that_does_not_stay_is_tried_a_few_times_then_left() {
    let (mut looks, mut garage, start) = (Looks::default(), Fake::default(), Instant::now());
    garage.stubborn = vec![BUMPER];
    looks.told(vehicle(1), 0, vec![BUMPER]);
    let mut now = start;
    for _ in 0..MAX_PASSES * 3 {
        looks.frame(&mut garage, copy, now);
        now += WAIT_EARLY;
    }
    assert_eq!(garage.calls().len(), MAX_PASSES as usize);
}

#[test]
fn a_look_waits_longer_after_a_while_and_a_few_go_on_a_frame() {
    let (mut looks, mut garage, start) = (Looks::default(), Fake::default(), Instant::now());
    garage.speed = 10.0;
    looks.told(vehicle(1), 0, vec![BUMPER]);
    looks.frame(&mut garage, copy, start);
    // After the early wait is over, it is looked at only every late wait.
    let late = start + EARLY_FOR + Duration::from_secs(1);
    looks.frame(&mut garage, copy, late);
    garage.speed = 0.0;
    looks.frame(&mut garage, copy, late + WAIT_EARLY);
    assert!(garage.calls().is_empty(), "not looked at yet");
    looks.frame(&mut garage, copy, late + WAIT_LATE);
    assert_eq!(garage.calls(), ["fit 100"]);
    // Five cars at once: a few a frame.
    let mut looks = Looks::default();
    let mut garage = Fake::default();
    for n in 1..=5 {
        looks.told(vehicle(n), POLICE, vec![]);
    }
    looks.frame(&mut garage, copy, start);
    assert_eq!(garage.calls().len(), APPLIES_PER_FRAME);
    // A look taken away is not fitted.
    looks.told(vehicle(5), 0, vec![]);
    looks.frame(&mut garage, copy, start);
    looks.frame(&mut garage, copy, start);
    assert_eq!(garage.calls().len(), 2);
}

#[test]
fn a_part_a_new_list_drops_comes_off_once_and_only_if_this_game_fitted_it() {
    let (mut looks, mut garage, now) = (Looks::default(), Fake::default(), Instant::now());
    // The spoiler was on before: not this game's.
    garage.slots.insert(REAR_SLOT, SPOILER);
    looks.told(vehicle(1), 0, vec![BUMPER, SPOILER]);
    looks.frame(&mut garage, copy, now);
    assert_eq!(garage.calls(), ["fit 100"]);
    // Both dropped: only the bumper this game fitted comes off, before the new part goes on.
    looks.told(vehicle(1), 0, vec![RED_PAINT]);
    garage.occupied = true;
    looks.frame(&mut garage, copy, now + WAIT_EARLY);
    assert!(
        garage.calls().is_empty(),
        "it waits for the car to stand empty"
    );
    garage.occupied = false;
    looks.frame(&mut garage, copy, now + WAIT_EARLY * 2);
    assert_eq!(garage.calls(), ["remove 100", "fit 300"]);
    assert_eq!(garage.slots.get(&REAR_SLOT), Some(&SPOILER));
    looks.frame(&mut garage, copy, now + WAIT_EARLY * 3);
    assert!(garage.calls().is_empty(), "removed once");
}

#[test]
fn no_look_takes_off_what_this_game_fitted_and_is_then_forgotten() {
    let (mut looks, mut garage, now) = (Looks::default(), Fake::default(), Instant::now());
    looks.told(vehicle(1), POLICE, vec![BUMPER]);
    looks.frame(&mut garage, copy, now);
    assert_eq!(garage.calls(), ["preset 77", "fit 100"]);
    looks.told(vehicle(1), 0, vec![]);
    looks.frame(&mut garage, copy, now + WAIT_EARLY);
    assert_eq!(garage.calls(), ["remove 100"]);
    // Forgotten: a part put back by someone else stays.
    garage.slots.insert(BODY_SLOT, BUMPER);
    looks.frame(&mut garage, copy, now + WAIT_EARLY * 2);
    assert!(garage.calls().is_empty());
    // A new copy has nothing of this game's to take off.
    looks.told(vehicle(2), 0, vec![BUMPER]);
    looks.frame(&mut garage, copy, now + WAIT_EARLY * 3);
    garage.calls();
    looks.told(vehicle(2), 0, vec![SPOILER]);
    let other = |_: EntityId| Some(9u128);
    looks.frame(&mut garage, other, now + WAIT_EARLY * 4);
    assert_eq!(garage.calls(), ["fit 200"]);
}
