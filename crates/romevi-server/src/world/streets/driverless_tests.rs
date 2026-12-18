// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::Instant;

use romevi_session::entity::{Kind, status};
use romevi_session::packet::Ambient;
use romevi_session::{DRIVER, PlayerId};

use super::*;
use crate::world::entities::{Lifetimes, Presence, Refusal, Registry};

const LIMITS: Limits = Limits {
    cell_peds: 8,
    cell_vehicles: 8,
    cell_parked: 8,
    player_peds: 8,
    player_vehicles: 8,
    player_parked: 8,
    closed: false,
};

/// A car of the streets at `x` moving at `speed` along x.
fn car(reference: u32, x: f32, speed: f32) -> Ambient {
    Ambient {
        reference,
        kind: Kind::Vehicle.code(),
        model: 0xC0FFEE,
        position: [x, 20.0, 0.0],
        rotation: [0.0; 3],
        velocity: [speed, 0.0, 0.0],
        engine: 1000.0,
        body: 1000.0,
        flags: 0,
        seat: None,
        appearance: Default::default(),
    }
}

fn person(reference: u32, x: f32, seat: Option<(u32, i8)>) -> Ambient {
    Ambient {
        kind: Kind::Ped.code(),
        model: 0xBEEF,
        engine: 200.0,
        body: 0.0,
        seat,
        ..car(reference, x, 0.0)
    }
}

/// A registry whose only cell near (0, 0) player 1's game populates.
fn populated() -> Registry {
    let mut registry = Registry::default();
    let player = Presence {
        id: PlayerId::new(1),
        position: Some([10.0, 10.0, 0.0]),
        active: true,
    };
    let lifetimes = Lifetimes {
        streets: LIMITS,
        ..Lifetimes::default()
    };
    registry.maintain(Instant::now(), &[player], lifetimes);
    registry
}

/// A moving car with nobody at its wheel is the game's traffic before it got a driver: refused,
/// and a passenger in it with it. A car with its driver, a slow one and a parked one are taken.
#[test]
fn a_moving_car_with_nobody_at_the_wheel_is_never_shared() {
    let mut registry = populated();
    let fast = DRIVERLESS_SPEED * 4.0;
    let proposals = [
        car(1, 20.0, fast),
        person(2, 20.0, Some((1, 0))),
        car(3, 40.0, fast),
        person(4, 40.0, Some((3, DRIVER))),
        car(5, 60.0, DRIVERLESS_SPEED / 2.0),
        Ambient {
            flags: status::PARKED,
            ..car(6, 80.0, 0.0)
        },
    ];
    let answers = settle(
        &mut registry,
        PlayerId::new(1),
        Some([10.0, 10.0, 0.0]),
        &proposals,
        LIMITS,
        Instant::now(),
    );
    let refused: Vec<u32> = answers
        .iter()
        .filter_map(|answer| match answer {
            Answer::Refused(reference, Refusal::Driverless) => Some(*reference),
            _ => None,
        })
        .collect();
    assert_eq!(refused, [1, 2]);
    let accepted = answers
        .iter()
        .filter(|answer| matches!(answer, Answer::Accepted(..)))
        .count();
    assert_eq!(accepted, 4, "{answers:?}");
}
