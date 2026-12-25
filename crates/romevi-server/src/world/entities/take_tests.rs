// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a simulating game takes up at a new generation (protocol 31): a resource's change names
//! only its own parts, so a moving car is never put back where the server last had it.

use std::time::Instant;

use romevi_session::entity::{
    Body, EntityId, Kind, PackedBody, Report, Take, door, ped, status, take,
};
use romevi_session::{DRIVER, PlayerId};

use super::*;

/// The game that drives it.
const DRIVER_ID: u64 = 1;
/// How fast it drives, in metres a second, along x.
const SPEED: f32 = 30.0;

/// A resource's change: the parts it names, and what it does to the body.
type Change = (Take, fn(&mut Body));

/// A car driven by player [`DRIVER_ID`] at [`SPEED`], its simulator, first reported at `x`.
fn driven(registry: &mut Registry, x: f32, now: Instant) -> EntityId {
    let id = registry
        .create(
            Kind::Vehicle,
            0xC0FFEE,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("garage".into()),
        )
        .unwrap();
    let driver = PlayerId::new(DRIVER_ID);
    registry
        .sit(driver, id, DRIVER, Some([0.0; 3]), false, now)
        .unwrap();
    assert_eq!(
        registry.get(id).unwrap().take,
        Take::ALL,
        "a hand-over takes all"
    );
    assert!(registry.report(driver, 1, &moving(id, registry, x, 0)));
    id
}

/// Its simulator's report at its current generation: at `x`, moving, with `doors` open.
fn moving(id: EntityId, registry: &Registry, x: f32, doors: u8) -> Report {
    let mut body = Body::at([x, 0.0, 0.0], 0.0);
    body.velocity = [SPEED, 0.0, 0.0];
    body.flags = status::ENGINE;
    body.doors = doors;
    Report {
        id,
        generation: registry.get(id).unwrap().generation,
        body: PackedBody::pack(&body).unwrap(),
    }
}

/// The server's body of `id`, as its views carry it.
fn body(registry: &Registry, id: EntityId) -> Body {
    registry.get(id).unwrap().body.unpack().unwrap()
}

#[test]
fn a_door_heading_engine_or_health_change_never_sets_a_moving_car_back() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let driver = PlayerId::new(DRIVER_ID);
    let id = driven(&mut registry, 100.0, now);
    assert_eq!(
        registry.get(id).unwrap().take,
        Take::NONE,
        "reported: all taken up"
    );
    let boot = 1 << 5;
    let changes: [Change; 5] = [
        (Take::doors(boot), |body| body.doors |= 1 << 5),
        (Take::parts(take::HEADING), |body| body.rotation[2] = 90.0),
        (Take::parts(take::ENGINE), |body| {
            body.flags &= !status::ENGINE
        }),
        (Take::parts(take::ENGINE_HEALTH), |body| body.engine = 400.0),
        (Take::parts(take::BODY_HEALTH), |body| body.body = 300.0),
    ];
    let mut sequence = 1;
    let mut x = 100.0;
    for (taken, change) in changes {
        let generation = registry.get(id).unwrap().generation;
        registry.change(id, taken, change).unwrap();
        let entity = registry.get(id).unwrap();
        assert_eq!(entity.generation, generation.wrapping_add(1).max(1));
        // The driving game is told to take this part up and nothing else: not where the car
        // is, not how fast it goes.
        assert_eq!(entity.packed().take, taken);
        assert!(!taken.has(take::POSITION) && !taken.has(take::VELOCITY));
        // A report it sent before it saw the change is dropped: no game sees the change undone.
        sequence += 1;
        let stale = Report {
            generation,
            ..moving(id, &registry, x + 1.0, 0)
        };
        assert!(!registry.report(driver, sequence, &stale));
        assert_eq!(
            body(&registry, id).position[0],
            x,
            "the stale place is not taken"
        );
        // It took the part up and drove on: the server takes its place as it reports it.
        x += SPEED / 10.0;
        sequence += 1;
        let doors = body(&registry, id).doors;
        assert!(registry.report(driver, sequence, &moving(id, &registry, x, doors)));
        let after = body(&registry, id);
        assert_eq!(after.position[0], x, "never set back");
        assert_eq!(after.velocity[0], SPEED);
        assert_eq!(registry.get(id).unwrap().take, Take::NONE);
    }
    assert_eq!(body(&registry, id).doors & boot, boot);
}

#[test]
fn changes_before_a_report_add_up_and_a_hand_over_takes_everything() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = driven(&mut registry, 0.0, now);
    registry
        .change(id, Take::doors(1 << 2), |body| body.doors |= 1 << 2)
        .unwrap();
    registry
        .change(id, Take::parts(take::HEADING | take::TILT), |body| {
            body.rotation = [90.0, 0.0, 45.0];
        })
        .unwrap();
    let both = Take::parts(take::HEADING | take::TILT).with(Take::doors(1 << 2));
    assert_eq!(registry.get(id).unwrap().take, both);
    assert!(both.valid() && both.doors & !door::KNOWN == 0);
    // Another game takes it over: it starts from the whole of the server's state.
    let other = PlayerId::new(DRIVER_ID + 1);
    registry.hand(id, Some(other));
    assert_eq!(registry.get(id).unwrap().take, Take::ALL);
}

/// A rider thrown off its bike: its own game says so, and the seat is free for everybody.
#[test]
fn a_ped_its_game_has_out_of_its_seat_gives_it_up_once_it_had_settled() {
    let start = Instant::now();
    let mut registry = Registry::default();
    let origin = || Origin::Resource("park".into());
    let body = Body {
        engine: 200.0,
        ..Body::at([0.0; 3], 0.0)
    };
    let bike = registry
        .create(Kind::Vehicle, 0xC0FFEE, &body, origin())
        .unwrap();
    let rider = registry.create(Kind::Ped, 0x1234, &body, origin()).unwrap();
    registry.sit_ped(rider, bike, DRIVER, start).unwrap();
    assert_eq!(registry.unseat_ped(rider, start), None, "still settling");
    let settled = start + std::time::Duration::from_secs(1);
    assert_eq!(registry.unseat_ped(rider, settled), Some((bike, DRIVER)));
    assert_eq!(registry.seat_of(holder(rider)), None);
}

/// Whether it lies limp is its game's word, down and up; that it is out of its seat is not kept.
#[test]
fn a_ped_lies_while_its_game_has_it_limp() {
    let mut registry = Registry::default();
    let game = PlayerId::new(1);
    let body = Body {
        engine: 200.0,
        ..Body::at([0.0; 3], 0.0)
    };
    let id = registry
        .create(Kind::Ped, 0x1234, &body, Origin::Resource("park".into()))
        .unwrap();
    registry.hand(id, Some(game));
    let generation = registry.get(id).unwrap().generation;
    for (sequence, flags, kept) in [(1, ped::LIMP | ped::UNSEATED, ped::LIMP), (2, 0, 0)] {
        let body = PackedBody::pack(&Body { flags, ..body }).unwrap();
        let report = Report {
            id,
            generation,
            body,
        };
        assert!(registry.report(game, sequence, &report));
        assert_eq!(registry.get(id).unwrap().body.flags, kept);
    }
}
