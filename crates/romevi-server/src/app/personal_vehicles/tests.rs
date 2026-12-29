// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The book and the world file of the personal vehicles. What scripts see of them is tested in
//! `crate::resources::api::personalvehicle`.

use super::book::{MAX_OUT, MAX_OWNED};
use super::record::{Access, Condition, MAX_NAME};
use super::*;
use crate::store::world_file::TestWorld;

/// Any model's key.
const MODEL: i64 = 0x1234;

fn record(owner: &str) -> Record {
    Record {
        owner: owner.into(),
        model: MODEL,
        name: Some("Van".into()),
        plate: Some("ROME 6".into()),
        preset: 0,
        parts: vec![7, 9],
        fitted: vec![2, 7, 9],
        data: Some(r#"{"price":5}"#.into()),
        kept: true,
        access: Access::Owner,
        condition: Condition {
            engine: 400.0,
            fuel: Some(0.5),
            ..Condition::default()
        },
        place: Some(Spot {
            position: [1.0, 2.0, 3.0],
            heading: 90.0,
            bucket: 0,
        }),
    }
}

#[test]
fn a_kept_vehicle_is_there_after_a_restart_and_no_number_comes_back() {
    let world = TestWorld::new("personal-vehicles");
    let open = || PersonalVehicles::load(Store::open(&world.open()).unwrap()).unwrap();
    let first = open();
    let (one, two) = {
        let mut book = first.book();
        (
            book.add(record("ada")).unwrap(),
            book.add(record("ada")).unwrap(),
        )
    };
    first.save(one);
    first.save(two);
    first.book().remove(two, "removed").unwrap();
    first.store.remove(two);
    // The last one that holds the file writes what waits, as a server that stops does.
    drop(first);

    let again = open();
    assert_eq!(again.book().list(None), [one]);
    assert_eq!(again.book().record(one), Some(&record("ada")));
    assert!(again.book().entity(one).is_none());
    assert!(again.book().add(record("ada")).unwrap() > two);
}

#[test]
fn a_scripts_parts_replace_its_earlier_ones_in_what_is_fitted() {
    let mut van = record("ada");
    van.set_parts(0, vec![9, 11]);
    assert_eq!((van.parts, van.fitted), (vec![9, 11], vec![2, 9]));
    let mut van = record("ada");
    van.set_parts(5, vec![9]);
    assert!(van.fitted.is_empty(), "another version brings its own kit");
    van.fitted = vec![1, 1];
    assert!(!van.valid());
}

#[test]
fn one_that_is_not_kept_never_reaches_the_file() {
    let vehicles = PersonalVehicles::load(Store::memory().unwrap()).unwrap();
    let passing = Record {
        kept: false,
        ..record("#5")
    };
    let id = vehicles.book().add(passing).unwrap();
    vehicles.save(id);
    assert!(vehicles.store.load().unwrap().0.is_empty());
}

#[test]
fn an_owner_has_so_many_and_so_many_out() {
    let mut book = Book::default();
    let ids: Vec<u64> = (0..MAX_OWNED)
        .map(|_| book.add(record("ada")).unwrap())
        .collect();
    assert_eq!(book.add(record("ada")), Err(Problem::Full));
    let theirs = book.add(record("bob")).unwrap();
    assert_eq!(book.give(theirs, "ada", true), Err(Problem::Full));
    let base = u64::from(romevi_session::entity::ENTITY_BASE);
    for (id, entity) in ids.iter().take(MAX_OUT).zip(base..) {
        assert!(book.may_go_out(*id).is_ok());
        book.went_out(*id, romevi_session::entity::EntityId::new(entity).unwrap());
    }
    assert_eq!(book.may_go_out(ids[0]).err(), Some(Problem::Out));
    assert_eq!(book.may_go_out(ids[MAX_OUT]).err(), Some(Problem::ManyOut));
    book.came_in(ids[0]);
    assert!(book.may_go_out(ids[MAX_OUT]).is_ok());
}

#[test]
fn what_is_outside_the_limits_is_no_vehicle() {
    assert!(record("ada").valid());
    let broken = |edit: fn(&mut Record)| {
        let mut wrong = record("ada");
        edit(&mut wrong);
        !wrong.valid()
    };
    assert!(broken(|it| it.model = 0));
    assert!(broken(|it| it.owner.clear()));
    assert!(broken(|it| it.plate = Some("TOO LONG 1".into())));
    assert!(broken(|it| it.name = Some("x".repeat(MAX_NAME + 1))));
    assert!(broken(|it| it.condition.fuel = Some(1.5)));
    assert!(broken(|it| it.condition.engine = f32::NAN));
    assert!(broken(|it| it.parts = vec![7, 7]));
}
