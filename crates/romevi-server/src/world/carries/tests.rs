// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The checks of a new carry and of one held, and what every game is told.

use super::rules::{BREAK, REACH};
use super::*;
use romevi_session::order::{Carries as Told, Order};

fn body(at: [f32; 3]) -> Body {
    Body {
        at,
        alive: true,
        bucket: 0,
        in_vehicle: false,
    }
}

fn party(id: u64) -> Party {
    Party {
        id,
        name: format!("player {id}"),
        account: None,
    }
}

fn carry(carrier: u64, carried: u64) -> Carry {
    Carry {
        carrier: party(carrier),
        carried: party(carried),
        resource: "rescue".into(),
    }
}

const HERE: [f32; 3] = [10.0, 20.0, 30.0];
const NEAR: [f32; 3] = [11.0, 21.0, 30.0];

#[test]
fn a_carry_needs_two_players_near_alive_on_foot_in_one_bucket() {
    let carries = Carries::default();
    let near = Some(body(NEAR));
    assert_eq!(carries.admit((1, Some(body(HERE))), (2, near)), Ok(()));
    assert_eq!(
        carries.admit((1, Some(body(HERE))), (1, Some(body(HERE)))),
        Err(Refused::Same)
    );
    assert_eq!(carries.admit((1, None), (2, near)), Err(Refused::Gone));
    let dead = Body {
        alive: false,
        ..body(HERE)
    };
    assert_eq!(
        carries.admit((1, Some(dead)), (2, near)),
        Err(Refused::Dead)
    );
    let driving = Body {
        in_vehicle: true,
        ..body(NEAR)
    };
    assert_eq!(
        carries.admit((1, Some(body(HERE))), (2, Some(driving))),
        Err(Refused::Vehicle)
    );
    let elsewhere = Body {
        bucket: 4,
        ..body(NEAR)
    };
    assert_eq!(
        carries.admit((1, Some(body(HERE))), (2, Some(elsewhere))),
        Err(Refused::Bucket)
    );
    let far = [HERE[0] + REACH + 0.5, HERE[1], HERE[2]];
    assert_eq!(
        carries.admit((1, Some(body(HERE))), (2, Some(body(far)))),
        Err(Refused::Far)
    );
}

#[test]
fn nobody_carries_two_or_is_carried_twice() {
    let mut carries = Carries::default();
    carries.start(carry(1, 2));
    let (here, near) = (Some(body(HERE)), Some(body(NEAR)));
    // The carrier picks up another, someone picks up the carried, the carried picks up.
    assert_eq!(carries.admit((1, here), (3, near)), Err(Refused::Busy));
    assert_eq!(carries.admit((3, here), (2, near)), Err(Refused::Busy));
    assert_eq!(carries.admit((2, here), (3, near)), Err(Refused::Busy));
    assert_eq!(carries.admit((3, here), (1, near)), Err(Refused::Busy));
    assert_eq!(carries.admit((3, here), (4, near)), Ok(()));
    assert_eq!(carries.of(1).map(|c| c.carried.id), Some(2));
    assert_eq!(carries.of(2).map(|c| c.carrier.id), Some(1));
    assert!(carries.of(3).is_none());
}

#[test]
fn a_carry_held_breaks_on_death_vehicle_bucket_leaving_or_drifting_apart() {
    let (here, near) = (Some(body(HERE)), Some(body(NEAR)));
    assert_eq!(Carries::broken(here, near), None);
    // Farther than a carry may start, nearer than it breaks: held.
    let stride = Some(body([HERE[0] + REACH * 2.0, HERE[1], HERE[2]]));
    assert_eq!(Carries::broken(here, stride), None);
    assert_eq!(Carries::broken(None, near), Some(Ended::Left));
    let dead = Body {
        alive: false,
        ..body(NEAR)
    };
    assert_eq!(Carries::broken(here, Some(dead)), Some(Ended::Died));
    let driving = Body {
        in_vehicle: true,
        ..body(HERE)
    };
    assert_eq!(Carries::broken(Some(driving), near), Some(Ended::Vehicle));
    let elsewhere = Body {
        bucket: 2,
        ..body(NEAR)
    };
    assert_eq!(Carries::broken(here, Some(elsewhere)), Some(Ended::Bucket));
    let gone_far = Some(body([HERE[0], HERE[1] + BREAK + 1.0, HERE[2]]));
    assert_eq!(Carries::broken(here, gone_far), Some(Ended::Far));
}

#[test]
fn every_game_is_told_the_whole_list_and_a_new_stream_only_when_there_is_one() {
    let mut carries = Carries::default();
    assert_eq!(carries.opening(), None);
    carries.start(carry(1, 2));
    carries.start(carry(5, 3));
    let told = Order::Carries(Told {
        pairs: vec![(1, 2), (5, 3)],
    });
    assert_eq!(carries.order(), told);
    assert_eq!(carries.opening(), Some(told));
    // Taken by either side.
    assert_eq!(carries.take(5).map(|c| c.carried.id), Some(3));
    assert_eq!(carries.take(2).map(|c| c.carrier.id), Some(1));
    assert!(carries.is_empty());
    assert_eq!(carries.order(), Order::Carries(Told { pairs: Vec::new() }));
}

#[test]
fn a_stopped_resource_names_its_carries() {
    let mut carries = Carries::default();
    carries.start(carry(1, 2));
    carries.start(Carry {
        resource: "other".into(),
        ..carry(3, 4)
    });
    assert_eq!(carries.of_resource("rescue"), [2]);
    assert_eq!(carries.of_resource("other"), [4]);
    assert!(carries.of_resource("none").is_empty());
    assert_eq!(Ended::Teleported.word(), "teleported");
    assert_eq!(Refused::Busy.word(), "taken");
}
