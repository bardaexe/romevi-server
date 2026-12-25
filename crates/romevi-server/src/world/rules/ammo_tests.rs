// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' ammunition through the world's rules: no honest shot without a round here, in
//! whatever order gives, shots, words and answers come.
use std::time::{Duration, Instant};

use romevi_session::entity::{Body, Detail, Kind, PedDetail};
use romevi_session::order::Ammo;
use romevi_session::packet::{Hit, ToServer};
use romevi_session::{Combat, Motion, Order, Player, PlayerId, Transform};

use crate::world::ammo::{FROM_PED, Gain};
use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::entities::Origin;
use crate::world::fights::{Claim, Refusal, ShotRules};
use crate::world::roster::{Requester, Seat};
use crate::world::{Moment, World};

const PISTOL: u32 = 0x6370_1876;
const NINE: u32 = 0x0BAD_CAFE;
const ME: PlayerId = PlayerId::new(1);
const TARGET: [f32; 3] = [20.0, 0.0, 0.0];

/// Player 1 with a pistol and no rounds, and player 2 to be hit.
fn world(now: Instant) -> World<()> {
    let mut world = World::new();
    for (id, at) in [(1, [0.0; 3]), (2, TARGET)] {
        let id = PlayerId::new(id);
        let pose = Transform::new(at, 0.0)
            .unwrap()
            .with_combat(Some(Combat {
                weapon: PISTOL,
                health: 200,
                max_health: 200,
                aim: None,
            }))
            .unwrap();
        world.players.insert(
            id,
            Player {
                id,
                name: format!("player {}", id.get()),
                motion: Some(Motion {
                    sequence: 1,
                    transform: Some(pose),
                }),
            },
        );
        let mut seat = Seat::new((), id.get(), now);
        seat.loaded = Some(world.world_epoch);
        seat.account = Some(format!("account:{}", id.get()));
        seat.standing.observe(pose, (now, 10_000), false);
        world.seats.insert(id, seat);
    }
    world.open_pouch(ME, &[], now).unwrap();
    world
}

fn moment(now: Instant) -> Moment {
    Moment {
        now,
        clock: 10_000,
        requires_spawn: false,
    }
}

fn say(world: &mut World<()>, packet: &ToServer, now: Instant) -> Decisions {
    let member = Requester {
        id: ME,
        connection: 1,
    };
    world.ammo_said(&member, packet, moment(now)).unwrap()
}

const PISTOL_TAKES: ToServer = ToServer::AmmoType {
    weapon: PISTOL,
    ammo: NINE,
};

/// Player 1 hits player 2 with pull `pull`: whether it counts.
fn shoot(world: &mut World<()>, pull: u8, now: Instant) -> bool {
    let claim = Claim {
        seen: 10_000,
        weapon: PISTOL,
        origin: [0.0, 0.0, 0.5],
        direction: [1.0, 0.0, 0.0],
        hit: Some(Hit {
            target: 2,
            point: TARGET,
            bone: 0,
        }),
        shooter: None,
        pull,
    };
    let member = Requester {
        id: ME,
        connection: 1,
    };
    let rules = ShotRules {
        check: Check::Off,
        from_game: Check::Off,
    };
    let decided = world
        .shot(
            &member,
            claim,
            moment(now),
            (200, &Default::default(), rules),
        )
        .unwrap();
    let refused = decided.orders.iter().any(|(_, order)| match order {
        Order::Refused(refused) => refused.code == Refusal::Rounds.told(),
        _ => false,
    });
    assert_eq!(refused, decided.harms.is_empty());
    !refused
}

/// What the game was told to change, in all.
fn ordered(decisions: &Decisions) -> i32 {
    let told = decisions
        .orders
        .iter()
        .filter_map(|(_, order)| match order {
            Order::Ammo(Ammo { weapons, types, .. }) => Some(weapons.iter().chain(types)),
            _ => None,
        });
    told.flatten().map(|(_, by)| by).sum()
}

#[test]
fn a_shot_needs_a_round_the_server_gave() {
    let now = Instant::now();
    let mut world = world(now);
    say(&mut world, &PISTOL_TAKES, now);
    assert!(!shoot(&mut world, 1, now));
    let given = world.give_ammo(ME, PISTOL, 2, now).unwrap();
    assert_eq!(ordered(&given), 2);
    assert_eq!(given.pouches, [("account:1".to_owned(), vec![(NINE, 2)])]);
    assert!(shoot(&mut world, 2, now) && shoot(&mut world, 3, now));
    assert!(!shoot(&mut world, 4, now));
    assert_eq!(world.ammo(ME, PISTOL), Some(0));
}

#[test]
fn rounds_given_before_the_type_is_known_are_there_for_the_first_shot() {
    let now = Instant::now();
    let mut world = world(now);
    let given = world.give_ammo(ME, PISTOL, 5, now).unwrap();
    let Some((_, Order::Ammo(order))) = given.orders.first() else {
        panic!("no order");
    };
    assert_eq!(order.weapons, [(PISTOL, 5)]);
    assert_eq!(world.ammo(ME, PISTOL), Some(5));
    assert!(shoot(&mut world, 1, now), "ahead of the word");
    say(&mut world, &PISTOL_TAKES, now);
    assert_eq!(world.ammo(ME, PISTOL), Some(4));
}

#[test]
fn taking_rounds_from_a_game_that_fires_refuses_none_of_its_shots() {
    let now = Instant::now();
    let mut world = world(now);
    say(&mut world, &PISTOL_TAKES, now);
    world.give_ammo(ME, PISTOL, 10, now).unwrap();
    let set = world.set_ammo(ME, PISTOL, 0, now).unwrap();
    assert_eq!(ordered(&set), -10);
    for pull in 1..=10 {
        assert!(shoot(&mut world, pull, now));
    }
    assert!(!shoot(&mut world, 11, now));
}

#[test]
fn what_the_game_gives_unasked_is_put_to_the_resources_and_taken_back_without_a_yes() {
    let now = Instant::now();
    let mut world = world(now);
    say(&mut world, &PISTOL_TAKES, now);
    let gained = ToServer::AmmoGained {
        ammo: NINE,
        rounds: 30,
    };
    let asked = say(&mut world, &gained, now);
    let gain = Gain {
        player: ME,
        ammo: NINE,
        rounds: 30,
        old: 0,
    };
    assert_eq!(asked.gains, [gain]);
    assert_eq!(ordered(&asked), 0);
    assert!(shoot(&mut world, 1, now), "while they are asked");
    let refused = world.settle_gain(gain, false, now);
    assert_eq!(ordered(&refused), -30);
    assert_eq!(world.ammo(ME, PISTOL), Some(0));
    let asked = say(&mut world, &gained, now);
    let kept = world.settle_gain(asked.gains[0], true, now);
    assert_eq!(ordered(&kept), 0);
    assert_eq!(kept.resources.len(), 1);
    assert_eq!(world.ammo(ME, PISTOL), Some(30));
}

#[test]
fn a_weapon_given_without_a_number_keeps_the_game_s_own_first_load() {
    let now = Instant::now();
    let mut world = world(now);
    world.expect_load(ME, PISTOL, now);
    say(&mut world, &PISTOL_TAKES, now);
    let load = ToServer::AmmoGained {
        ammo: NINE,
        rounds: 24,
    };
    let first = say(&mut world, &load, now);
    assert!(first.gains.is_empty() && first.orders.is_empty());
    assert_eq!(say(&mut world, &load, now).gains.len(), 1, "once");
}

#[test]
fn a_fallen_person_s_rounds_are_taken_once_and_no_more_than_they_leave() {
    let now = Instant::now();
    let mut world = world(now);
    say(&mut world, &PISTOL_TAKES, now);
    let detail = Detail::Ped(PedDetail {
        weapon: PISTOL,
        ..PedDetail::default()
    });
    let mut fallen = Body::at([3.0, 0.0, 0.0], 0.0);
    fallen.flags = romevi_session::entity::ped::DEAD;
    let origin = Origin::Resource("gang".into());
    world
        .entities
        .create_with(Kind::Ped, 0xBEEF, &fallen, origin, detail)
        .unwrap();
    let gained = ToServer::AmmoGained {
        ammo: NINE,
        rounds: FROM_PED + 40,
    };
    let kept = say(&mut world, &gained, now);
    assert!(kept.gains.is_empty());
    assert_eq!(ordered(&kept), -40);
    assert_eq!(world.ammo(ME, PISTOL), Some(FROM_PED));
    assert_eq!(
        say(&mut world, &gained, now).gains.len(),
        1,
        "once a person"
    );
}

#[test]
fn rounds_are_kept_through_a_spawn_and_a_lost_connection_and_opened_once() {
    let now = Instant::now();
    let mut world = world(now);
    say(&mut world, &PISTOL_TAKES, now);
    world.give_ammo(ME, PISTOL, 12, now).unwrap();
    let seat = world.seats.get_mut(&ME).unwrap();
    seat.standing.respawn();
    seat.restart((), 9, now);
    assert_eq!(world.ammo(ME, PISTOL), Some(12));
    // What an earlier visit left is not added again.
    let Some(Order::Ammo(opening)) = world.open_pouch(ME, &[(NINE, 500)], now) else {
        panic!("no order");
    };
    assert!(opening.fresh);
    assert_eq!(opening.types, [(NINE, 12)]);
    // A new visit starts with what was kept, and nothing else.
    let mut fresh = Seat::new((), 9, now);
    fresh.account = Some("account:1".into());
    world.seats.insert(ME, fresh);
    let Some(Order::Ammo(opening)) = world.open_pouch(ME, &[(NINE, 7)], now) else {
        panic!("no order");
    };
    assert_eq!(opening.types, [(NINE, 7)]);
}

#[test]
fn rounds_fired_are_kept_once_in_a_while() {
    let start = Instant::now();
    let mut world = world(start);
    say(&mut world, &PISTOL_TAKES, start);
    world.give_ammo(ME, PISTOL, 50, start).unwrap();
    let later = start + Duration::from_secs(10);
    let mut kept = 0;
    for (pull, now) in [(1, start), (2, start), (3, later), (4, later)] {
        let mut decisions = Decisions::default();
        shoot(&mut world, pull, now);
        world.keep_pouch(ME, now, false, &mut decisions);
        kept += decisions.pouches.len();
    }
    // The shot itself kept the third; nothing was left to keep after it.
    assert_eq!(kept, 0);
    let mut decisions = Decisions::default();
    world.keep_pouch(ME, later, true, &mut decisions);
    assert_eq!(
        decisions.pouches,
        [("account:1".to_owned(), vec![(NINE, 46)])]
    );
}

#[test]
fn a_vehicle_s_weapon_has_no_end_of_rounds_until_a_resource_sets_a_number() {
    let now = Instant::now();
    let mut world = world(now);
    let body = Body::at([1.0, 0.0, 0.0], 0.0);
    let origin = Origin::Resource("army".into());
    let tank = world
        .entities
        .create(Kind::Vehicle, 0xC0FFEE, &body, origin)
        .unwrap();
    world.entities.sit(ME, tank, -1, None, true, now).unwrap();
    let trigger = |pull| (77, crate::world::ammo::Trigger::Pull(pull, 1));
    let fire = |world: &mut World<()>, pull| world.spend_round(ME, trigger(pull), false, now);
    assert!((1..=200).all(|pull| fire(&mut world, pull)));
    world.set_vehicle_ammo(tank, 77, Some(2)).unwrap();
    assert!(fire(&mut world, 1) && fire(&mut world, 2) && !fire(&mut world, 3));
    world.set_vehicle_ammo(tank, 77, None).unwrap();
    assert!(fire(&mut world, 4));
}

#[test]
fn a_loss_the_game_told_once_is_read_when_it_stood_and_filled_up_from_there() {
    let start = Instant::now();
    let mut world = world(start);
    say(&mut world, &PISTOL_TAKES, start);
    world.give_ammo(ME, PISTOL, 30, start).unwrap();
    let told = start + Duration::from_secs(60);
    let lost = ToServer::AmmoReport {
        ammo: NINE,
        rounds: 4,
    };
    say(&mut world, &lost, told);
    world.settle_ammo(ME, told);
    assert_eq!(world.ammo(ME, PISTOL), Some(30), "it may be a shot's");
    // Nothing else comes from that game.
    let later = told + Duration::from_secs(10);
    let filled = world.set_ammo(ME, PISTOL, 30, later).unwrap();
    assert_eq!(world.ammo(ME, PISTOL), Some(30));
    let ordered = filled.orders.iter().flat_map(|(_, order)| match order {
        Order::Ammo(ammo) => ammo.types.clone(),
        _ => Vec::new(),
    });
    assert_eq!(ordered.collect::<Vec<_>>(), [(NINE, 26)]);
}
