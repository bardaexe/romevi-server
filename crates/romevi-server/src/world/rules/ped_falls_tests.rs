// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped's fall on a resource's request, the games' word on what they can do, and fight styles.
use std::time::{Duration, Instant};

use romevi_session::entity::{
    Body, EntityId, KNOCK_DOWN_MAX_MS, PedDetail, PedSupport, Task, ped_flag,
};
use romevi_session::{DRIVER, Error, PlayerId};

use crate::world::World;
use crate::world::peds::{GET_UP_ALLOWANCE, NoFall};
use crate::world::roster::Requester;
use crate::world::rules::tests::{LIMITS, MODEL, member, world};

/// How long the tests' falls last, in milliseconds.
const FALL_MS: u16 = 2000;
/// A fight style's hash, as a resource would give it.
const STYLE: u32 = 0x5BA3_1D2E;

/// A world with players 1 and 2 and a ped beside player 1 that player 1's game simulates; that
/// game said it can make a ped fall.
fn standing(now: Instant) -> (World<()>, EntityId) {
    let mut world = world(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])], now);
    let (ped, _) = world
        .create_ped("guards", MODEL, ([1.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    world.entities.hand(ped, Some(PlayerId::new(1)));
    let able = PedSupport { knock_down: true };
    world.ped_support(&member(1), able).unwrap();
    (world, ped)
}

fn detail(world: &World<()>, ped: EntityId) -> PedDetail {
    world.entities.get(ped).unwrap().ped().unwrap().clone()
}

#[test]
fn a_fall_raises_the_number_and_keeps_its_time() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    assert_eq!(detail(&world, ped).fall, 0);
    world.knock_down(ped, FALL_MS, start).unwrap();
    let fallen = detail(&world, ped);
    assert_eq!((fallen.fall, fallen.fall_ms), (1, FALL_MS));
    // A length past the bounds is kept within them.
    let later = start + Duration::from_secs(60);
    world.knock_down(ped, u16::MAX, later).unwrap();
    let fallen = detail(&world, ped);
    assert_eq!((fallen.fall, fallen.fall_ms), (2, KNOCK_DOWN_MAX_MS));
}

#[test]
fn a_fall_leaves_the_task_alone() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.give_task(ped, Task::Wander, start).unwrap();
    let number = detail(&world, ped).task_number;
    world.task_ended(&member(1), ped.get(), number).unwrap();
    let before = detail(&world, ped);
    world.knock_down(ped, FALL_MS, start).unwrap();
    let after = detail(&world, ped);
    assert_eq!(after.task, Task::Wander);
    assert_eq!(after.task_number, before.task_number);
    assert_ne!(after.flags & ped_flag::TASK_ENDED, 0);
}

#[test]
fn a_second_fall_during_the_first_changes_nothing() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.knock_down(ped, FALL_MS, start).unwrap();
    let first = detail(&world, ped);
    let up = start + Duration::from_millis(FALL_MS.into()) + GET_UP_ALLOWANCE;
    let almost = up - Duration::from_millis(1);
    assert_eq!(world.knock_down(ped, FALL_MS, almost), Err(NoFall::Down));
    assert_eq!(detail(&world, ped), first);
    world.knock_down(ped, FALL_MS, up).unwrap();
    assert_eq!(detail(&world, ped).fall, first.fall + 1);
}

#[test]
fn a_dead_ped_does_not_fall() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.set_ped_health(ped, 0.0).unwrap();
    assert_eq!(world.knock_down(ped, FALL_MS, start), Err(NoFall::Dead));
    assert_eq!(detail(&world, ped).fall, 0);
}

#[test]
fn a_seated_ped_does_not_fall() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    let (car, _) = world
        .create_vehicle("garage", MODEL, &Body::at([2.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    world.put_ped_in_vehicle(ped, (car, DRIVER), start).unwrap();
    assert_eq!(world.knock_down(ped, FALL_MS, start), Err(NoFall::Seated));
    assert_eq!(detail(&world, ped).fall, 0);
}

#[test]
fn a_ped_that_is_gone_or_no_ped() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    let (car, _) = world
        .create_vehicle("garage", MODEL, &Body::at([2.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    assert_eq!(world.knock_down(car, FALL_MS, start), Err(NoFall::Gone));
    let nobody = EntityId::new(u64::from(ped.get()) + 1000).unwrap();
    assert_eq!(world.knock_down(nobody, FALL_MS, start), Err(NoFall::Gone));
}

#[test]
fn a_ped_nobody_simulates_is_unsupported() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.entities.hand(ped, None);
    assert_eq!(
        world.knock_down(ped, FALL_MS, start),
        Err(NoFall::Unsupported)
    );
    assert_eq!(NoFall::Unsupported.word(), "unsupported");
}

#[test]
fn a_game_that_cannot_is_unsupported() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world
        .ped_support(&member(1), PedSupport { knock_down: false })
        .unwrap();
    assert_eq!(
        world.knock_down(ped, FALL_MS, start),
        Err(NoFall::Unsupported)
    );
    assert_eq!(detail(&world, ped).fall, 0);
}

#[test]
fn only_the_simulating_games_word_counts() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.entities.hand(ped, Some(PlayerId::new(2)));
    // Player 2's game said nothing: as good as no.
    assert_eq!(
        world.knock_down(ped, FALL_MS, start),
        Err(NoFall::Unsupported)
    );
    world
        .ped_support(&member(2), PedSupport { knock_down: true })
        .unwrap();
    world.knock_down(ped, FALL_MS, start).unwrap();
}

#[test]
fn support_is_taken_from_the_seats_own_connection_only() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.entities.hand(ped, Some(PlayerId::new(2)));
    let stranger = Requester {
        id: PlayerId::new(2),
        connection: 7,
    };
    let able = PedSupport { knock_down: true };
    assert!(matches!(
        world.ped_support(&stranger, able),
        Err(Error::Key)
    ));
    let nobody = member(9);
    assert!(matches!(world.ped_support(&nobody, able), Err(Error::Key)));
    assert_eq!(
        world.knock_down(ped, FALL_MS, start),
        Err(NoFall::Unsupported)
    );
}

#[test]
fn a_seat_taken_back_forgets_its_support() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    let seat = world.seats.get_mut(&PlayerId::new(1)).unwrap();
    let connection = seat.connection;
    seat.restart((), connection, start);
    assert_eq!(
        world.knock_down(ped, FALL_MS, start),
        Err(NoFall::Unsupported)
    );
}

#[test]
fn a_fight_style_is_kept_and_cleared() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.set_ped(ped, |ped| ped.fight_style = STYLE).unwrap();
    assert_eq!(detail(&world, ped).fight_style, STYLE);
    // A dead ped keeps it, as it keeps its group.
    world.set_ped_health(ped, 0.0).unwrap();
    world.set_ped(ped, |ped| ped.fight_style = 0).unwrap();
    assert_eq!(detail(&world, ped).fight_style, 0);
}
