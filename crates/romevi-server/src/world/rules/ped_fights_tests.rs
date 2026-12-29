// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A ped's fall on a resource's request, the games' word on what they can do, and fight styles.
use std::time::{Duration, Instant};

use romevi_session::entity::{
    Body, EntityId, KNOCK_DOWN_MAX_MS, PedDetail, PedSupport, Task, ped_flag,
};
use romevi_session::order::PedFights;
use romevi_session::{DRIVER, Error, Order, PlayerId};

use crate::world::World;
use crate::world::decisions::Decisions;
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

/// Why `ped` does not fall at `now`.
fn refused(world: &mut World<()>, ped: EntityId, now: Instant) -> NoFall {
    match world.knock_down(ped, FALL_MS, now) {
        Ok(_) => panic!("it falls"),
        Err(why) => why,
    }
}

fn detail(world: &World<()>, ped: EntityId) -> PedDetail {
    world.entities.get(ped).unwrap().ped().unwrap().clone()
}

/// What was told to whom.
fn told(decisions: &Decisions) -> Vec<(u64, PedFights)> {
    assert!(
        decisions.everyone.is_empty(),
        "never to a game that is older"
    );
    let fights = |order: &Order| match order {
        Order::PedFights(fights) => fights.clone(),
        other => panic!("not of peds' fights: {other:?}"),
    };
    let orders = decisions.orders.iter();
    orders
        .map(|(to, order)| (to.get(), fights(order)))
        .collect()
}

fn falls(ped: EntityId, ms: u16) -> PedFights {
    PedFights {
        falls: vec![(ped.get(), ms)],
        ..PedFights::default()
    }
}

fn styles(ped: EntityId, style: u32) -> PedFights {
    PedFights {
        styles: vec![(ped.get(), style)],
        ..PedFights::default()
    }
}

#[test]
fn a_fall_goes_to_the_simulating_game_within_its_bounds() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    let fallen = world.knock_down(ped, FALL_MS, start).unwrap();
    assert_eq!(told(&fallen), [(1, falls(ped, FALL_MS))]);
    let later = start + Duration::from_secs(60);
    let fallen = world.knock_down(ped, u16::MAX, later).unwrap();
    assert_eq!(told(&fallen), [(1, falls(ped, KNOCK_DOWN_MAX_MS))]);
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
    assert_eq!(detail(&world, ped), before);
    assert_ne!(before.flags & ped_flag::TASK_ENDED, 0);
}

#[test]
fn a_second_fall_during_the_first_changes_nothing() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.knock_down(ped, FALL_MS, start).unwrap();
    let up = start + Duration::from_millis(FALL_MS.into()) + GET_UP_ALLOWANCE;
    let almost = up - Duration::from_millis(1);
    assert_eq!(refused(&mut world, ped, almost), NoFall::Down);
    world.knock_down(ped, FALL_MS, up).unwrap();
}

#[test]
fn a_dead_ped_does_not_fall() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.set_ped_health(ped, 0.0).unwrap();
    assert_eq!(refused(&mut world, ped, start), NoFall::Dead);
}

#[test]
fn a_seated_ped_does_not_fall() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    let (car, _) = world
        .create_vehicle("garage", MODEL, &Body::at([2.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    world.put_ped_in_vehicle(ped, (car, DRIVER), start).unwrap();
    assert_eq!(refused(&mut world, ped, start), NoFall::Seated);
}

#[test]
fn a_ped_that_is_gone_or_no_ped() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    let (car, _) = world
        .create_vehicle("garage", MODEL, &Body::at([2.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    assert_eq!(refused(&mut world, car, start), NoFall::Gone);
    let nobody = EntityId::new(u64::from(ped.get()) + 1000).unwrap();
    assert_eq!(refused(&mut world, nobody, start), NoFall::Gone);
}

#[test]
fn a_ped_nobody_simulates_is_unsupported() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.entities.hand(ped, None);
    assert_eq!(refused(&mut world, ped, start), NoFall::Unsupported);
    assert_eq!(NoFall::Unsupported.word(), "unsupported");
}

#[test]
fn a_game_that_cannot_is_unsupported() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world
        .ped_support(&member(1), PedSupport { knock_down: false })
        .unwrap();
    assert_eq!(refused(&mut world, ped, start), NoFall::Unsupported);
}

#[test]
fn only_the_simulating_games_word_counts() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    world.entities.hand(ped, Some(PlayerId::new(2)));
    // Player 2's game said nothing: as good as no.
    assert_eq!(refused(&mut world, ped, start), NoFall::Unsupported);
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
    assert_eq!(refused(&mut world, ped, start), NoFall::Unsupported);
}

#[test]
fn a_seat_taken_back_forgets_its_support() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    let seat = world.seats.get_mut(&PlayerId::new(1)).unwrap();
    let connection = seat.connection;
    seat.restart((), connection, start);
    assert_eq!(refused(&mut world, ped, start), NoFall::Unsupported);
}

#[test]
fn a_fight_style_is_told_to_the_games_that_know_it() {
    let start = Instant::now();
    let (mut world, ped) = standing(start);
    // Player 2's game never said `ped.support`: it is an older one, which cannot read the order.
    let set = world.set_fight_style(ped, STYLE).unwrap();
    assert_eq!(told(&set), [(1, styles(ped, STYLE))]);
    assert!(world.set_fight_style(ped, STYLE).unwrap().is_empty());
    // A game that comes later hears them all, also of a dead ped.
    world.set_ped_health(ped, 0.0).unwrap();
    let cannot = PedSupport { knock_down: false };
    let all = world.ped_support(&member(2), cannot).unwrap();
    assert_eq!(told(&all), [(2, styles(ped, STYLE))]);
    let own = world.set_fight_style(ped, 0).unwrap();
    assert_eq!(told(&own), [(1, styles(ped, 0)), (2, styles(ped, 0))]);
    let none = world.ped_support(&member(2), cannot).unwrap();
    assert!(none.is_empty());
}
