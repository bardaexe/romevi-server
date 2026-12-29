// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shared entities drawn between, and a little past, the bodies the views had.

use super::curve::body_at;
use super::*;
use crate::entity::{Body, Detail, ENTITY_BASE, Kind, Take};
use std::collections::VecDeque;

/// How far apart the views are, in milliseconds.
const EVERY: u32 = 25;
const SPEED: f32 = 20.0;

fn entity(kind: Kind, body: Body) -> Shared {
    Shared {
        id: EntityId::new(u64::from(ENTITY_BASE)).unwrap(),
        kind,
        model: 7,
        body,
        simulator: Some(PlayerId::new(2)),
        generation: 1,
        take: Take::ALL,
        seats: vec![],
        street: false,
        event: false,
        detail: Detail::None,
    }
}

/// Something that drives along x at [`SPEED`], `ms` milliseconds after it was at 0.
fn driving(ms: f64) -> Body {
    Body {
        velocity: [SPEED, 0.0, 0.0],
        ..Body::at([SPEED * (ms / 1000.0) as f32, 0.0, 0.0], 0.0)
    }
}

/// How far behind the newest view's time it is drawn at `local`, in milliseconds.
fn behind(remotes: &Remotes, local: f64) -> f64 {
    let x = remotes.entities(local, None)[0].body.position[0];
    local - f64::from(x / SPEED) * 1000.0
}

/// Views of something of `kind` that drives, each `late` of its number milliseconds late.
fn seen(kind: Kind, late: impl Fn(u32) -> f64) -> (Remotes, f64) {
    let mut remotes = Remotes::default();
    let mut local = 0.0;
    for n in 0..200u32 {
        let at = n * EVERY;
        local = f64::from(at) + late(n);
        remotes.receive(at, local, &[], &[entity(kind, driving(f64::from(at)))]);
    }
    (remotes, local)
}

#[test]
fn an_entity_is_drawn_as_late_as_its_line_asks_and_a_vehicle_later_than_nothing() {
    let (good, now) = seen(Kind::Ped, |_| 0.0);
    let even = behind(&good, now);
    assert!((30.0..45.0).contains(&even), "{even}");
    let (poor, now) = seen(Kind::Ped, |n| if n % 4 == 0 { 20.0 } else { 0.0 });
    let uneven = behind(&poor, now);
    assert!(uneven > even + 10.0, "{uneven}");
    let (car, now) = seen(Kind::Vehicle, |_| 0.0);
    let ahead = behind(&car, now);
    assert!((-1.0..5.0).contains(&ahead), "{ahead}");
}

#[test]
fn a_late_body_is_gone_over_to_without_a_jump() {
    let (mut remotes, now) = seen(Kind::Vehicle, |_| 0.0);
    // Nothing for 200 ms, in which it braked to a stand.
    let last = driving(f64::from(199 * EVERY)).position[0];
    let there = Body::at([last + 0.5, 0.0, 0.0], 0.0);
    let late = now + 200.0;
    let before = remotes.entities(late, None)[0].body.position[0];
    remotes.receive(
        199 * EVERY + 200,
        late,
        &[],
        &[entity(Kind::Vehicle, there)],
    );
    let after = remotes.entities(late, None)[0].body.position[0];
    assert!((after - before).abs() < 0.05, "{before} to {after}");
    let settled = remotes.entities(late + 600.0, None)[0].body.position[0];
    assert!((settled - there.position[0]).abs() < 0.05, "{settled}");
}

#[test]
fn a_vehicle_is_carried_on_along_its_turn_and_its_braking() {
    let at = |time: f64, body: Body| (time, body);
    let mut braking = VecDeque::from([
        at(
            0.0,
            Body {
                velocity: [2.0, 0.0, 0.0],
                ..Body::at([0.0; 3], 0.0)
            },
        ),
        at(
            50.0,
            Body {
                velocity: [1.0, 0.0, 0.0],
                ..Body::at([0.075, 0.0, 0.0], 10.0)
            },
        ),
    ]);
    // It stands 50 ms after its newest body, 2.5 cm farther, and does not roll back.
    let on = body_at(&braking, 150.0, true).unwrap();
    assert!((on.position[0] - 0.1).abs() < 1e-3, "{on:?}");
    assert!(on.velocity[0].abs() < 1e-3);
    // Its turn of 10 degrees in 50 ms goes on.
    let turned = body_at(&braking, 100.0, true).unwrap();
    assert!((turned.rotation[2] - 20.0).abs() < 0.1, "{turned:?}");
    // Something that is no vehicle goes on at its speed.
    let plain = body_at(&braking, 100.0, false).unwrap();
    assert!((plain.position[0] - 0.125).abs() < 1e-3);
    assert_eq!(plain.rotation[2], 10.0);
    // A crash says nothing of what comes after: at the speed it has now.
    braking[0].1.velocity = [30.0, 0.0, 0.0];
    let crashed = body_at(&braking, 100.0, true).unwrap();
    assert!((crashed.position[0] - 0.125).abs() < 1e-3, "{crashed:?}");
}
