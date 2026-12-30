// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server holds of a vehicle's parts, by itself.
use romevi_session::entity::ENTITY_BASE;

use super::*;

fn car() -> EntityId {
    EntityId::new(u64::from(ENTITY_BASE) + 1).unwrap()
}

fn reading(revision: u32, parts: &[u32]) -> FittedReading {
    FittedReading {
        entity: car().get(),
        revision,
        parts: PartList(parts.to_vec()),
        ..FittedReading::default()
    }
}

fn change(on: &[u32], off: &[u32]) -> Change {
    Change {
        preset: 0,
        on: on.to_vec(),
        off: off.to_vec(),
    }
}

#[test]
fn a_reading_settles_a_change_and_one_from_before_it_is_refused() {
    let mut parts = Parts::default();
    assert_eq!(parts.read(car(), reading(0, &[2, 1])), Read::Settled);
    assert_eq!(parts.told(car()).unwrap().fitted.0, [1, 2]);
    assert!(parts.change(car(), &change(&[3], &[2])));
    let told = parts.told(car()).unwrap();
    assert_eq!((told.revision, told.on, told.off), (1, vec![3], vec![2]));
    assert_eq!(parts.everything(car()), Some(vec![1, 3]));
    // It crossed the change.
    assert_eq!(parts.read(car(), reading(0, &[1, 2])), Read::Refused);
    assert_eq!(parts.read(car(), reading(1, &[1, 3])), Read::Settled);
    let told = parts.told(car()).unwrap();
    assert!(told.on.is_empty() && told.off.is_empty());
    assert_eq!(told.fitted.0, [1, 3]);
}

#[test]
fn a_change_in_the_game_itself_says_what_went_and_came() {
    let mut parts = Parts::default();
    parts.read(car(), reading(0, &[1, 2]));
    let read = parts.read(car(), reading(0, &[1, 5]));
    let changed = Read::Changed {
        gone: vec![2],
        new: vec![5],
    };
    assert_eq!(read, changed);
    let same = Read::Changed {
        gone: vec![],
        new: vec![],
    };
    assert_eq!(parts.read(car(), reading(0, &[5, 1])), same);
    assert_eq!(parts.read(car(), reading(0, &[])), Read::Refused);
    assert_eq!(parts.read(car(), reading(0, &[7, 7])), Read::Refused);
}

#[test]
fn what_the_vehicle_has_already_is_no_change_and_the_last_word_counts() {
    let mut parts = Parts::default();
    parts.read(car(), reading(0, &[1, 2]));
    assert!(!parts.change(car(), &change(&[2], &[9])));
    assert!(parts.change(car(), &change(&[3, 4], &[])));
    assert!(parts.change(car(), &change(&[3], &[])));
    assert_eq!(parts.told(car()).unwrap().on, [4, 3]);
    assert!(parts.change(car(), &change(&[], &[3])));
    assert_eq!(parts.told(car()).unwrap().on, [4]);
}

#[test]
fn a_part_taken_back_before_a_game_read_it_is_taken_off_there_too() {
    let mut parts = Parts::default();
    parts.read(car(), reading(0, &[1, 2]));
    parts.change(car(), &change(&[3], &[]));
    parts.change(car(), &change(&[], &[3]));
    let told = parts.told(car()).unwrap();
    assert_eq!((told.on, told.off), (vec![], vec![3]));
    assert_eq!(parts.everything(car()), Some(vec![1, 2]));
    // Given again: it stays on.
    parts.change(car(), &change(&[3], &[]));
    let told = parts.told(car()).unwrap();
    assert_eq!((told.on, told.off), (vec![3], vec![]));
}

#[test]
fn another_version_of_the_model_drops_what_was_read() {
    let mut parts = Parts::default();
    parts.read(car(), reading(0, &[1, 2]));
    let version = Change {
        preset: 7,
        on: vec![3],
        off: vec![],
    };
    assert!(parts.change(car(), &version));
    let told = parts.told(car()).unwrap();
    assert!(told.fitted.is_empty());
    assert_eq!((told.preset, told.on), (7, vec![3]));
    assert_eq!(parts.everything(car()), None);
    assert!(!parts.change(car(), &version), "the same again");
}

#[test]
fn a_change_never_grows_past_what_one_vehicle_has() {
    let mut parts = Parts::default();
    let most = MAX_VEHICLE_LOOK_PARTS as u32;
    let first: Vec<u32> = (1..=most).collect();
    parts.change(car(), &change(&first, &[]));
    parts.change(car(), &change(&[most + 1], &[]));
    let on = parts.told(car()).unwrap().on;
    assert_eq!(on.len(), MAX_VEHICLE_LOOK_PARTS);
    assert_eq!(on.last(), Some(&(most + 1)));
}

#[test]
fn liveries_follow_the_reading_and_a_resource_and_gone_vehicles_are_forgotten() {
    let mut parts = Parts::default();
    let mut with_livery = reading(0, &[1, 6]);
    with_livery.liveries = [6, 0];
    parts.read(car(), with_livery);
    assert_eq!(parts.liveries(car()), Some([6, 0]));
    parts.change(car(), &change(&[8], &[6]));
    assert_eq!(parts.liveries(car()), Some([0, 0]));
    parts.set_livery(car(), 1, 8);
    assert_eq!(parts.liveries(car()), Some([0, 8]));
    parts.forget_gone(|_| false);
    assert!(parts.told(car()).is_none());
}

#[test]
fn a_vehicle_put_away_comes_back_with_its_parts() {
    let mut parts = Parts::default();
    parts.restore(car(), 7, vec![1, 2]);
    let again = Change {
        preset: 7,
        on: vec![2],
        off: vec![],
    };
    assert!(!parts.change(car(), &again));
    assert_eq!(parts.told(car()).unwrap().fitted.0, [1, 2]);
}
