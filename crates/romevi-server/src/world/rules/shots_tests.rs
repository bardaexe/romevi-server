// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A hit against what the shooter's game shows, what the server gave and what resources allow.
use std::time::{Duration, Instant};

use romevi_script::FightRule;
use romevi_session::packet::Hit;
use romevi_session::{Action, Combat, Motion, Order, Player, PlayerId, Transform, action};

use crate::world::checks::Check;
use crate::world::decisions::Decisions;
use crate::world::fights::{Claim, Refusal, ShotRules};
use crate::world::roster::{Requester, Seat};
use crate::world::{Moment, World};

/// Two of the server's weapon table (a pistol and another).
const PISTOL: u32 = 0x6370_1876;
const RIFLE: u32 = 0x29EB_8AE0;
/// Where the target stands.
const TARGET: [f32; 3] = [40.0, 0.0, 0.0];
const STRICT: ShotRules = ShotRules {
    check: Check::Refuse,
    from_game: Check::Off,
};

fn holding(at: [f32; 3], weapon: u32) -> Transform {
    Transform::new(at, 0.0)
        .unwrap()
        .with_combat(Some(Combat {
            weapon,
            health: 200,
            max_health: 200,
            aim: None,
        }))
        .unwrap()
}

/// Player 1 with a pistol in hand at the origin, and player 2 at [`TARGET`].
fn world(now: Instant) -> World<()> {
    let mut world = World::new();
    for (id, at) in [(1, [0.0; 3]), (2, TARGET)] {
        let id = PlayerId::new(id);
        let mut seat = Seat::new((), id.get(), now);
        seat.loaded = Some(world.world_epoch);
        world.seats.insert(id, seat);
        world.players.insert(
            id,
            Player {
                id,
                name: format!("player {}", id.get()),
                motion: None,
            },
        );
        pose(&mut world, id.get(), holding(at, PISTOL), now);
    }
    world
}

/// Player `id`'s game sent `pose` at `now`.
fn pose(world: &mut World<()>, id: u64, pose: Transform, now: Instant) {
    let id = PlayerId::new(id);
    world.players.get_mut(&id).unwrap().motion = Some(Motion {
        sequence: 1,
        transform: Some(pose),
    });
    let seat = world.seats.get_mut(&id).unwrap();
    seat.standing.observe(pose, (now, 10_000), false);
}

/// Player 1 hits player 2 with `weapon` from `origin`, seen at `seen`.
fn hit(
    world: &mut World<()>,
    (weapon, origin, seen): (u32, [f32; 3], u32),
    now: Instant,
    rules: ShotRules,
) -> Decisions {
    let claim = Claim {
        seen,
        weapon,
        origin,
        direction: std::array::from_fn(|i| TARGET[i] - origin[i]),
        hit: Some(Hit {
            target: 2,
            point: TARGET,
            bone: 0,
        }),
        shooter: None,
        pull: 0,
    };
    let moment = Moment {
        now,
        clock: 10_000,
        requires_spawn: false,
    };
    let member = Requester {
        id: PlayerId::new(1),
        connection: 1,
    };
    world
        .shot(&member, claim, moment, (200, &Default::default(), rules))
        .unwrap()
}

/// Why the hit was refused; none when it was taken.
fn refused(decisions: &Decisions) -> Option<u32> {
    let code = decisions.orders.iter().find_map(|(_, order)| match order {
        Order::Refused(refused) => Some(refused.code),
        _ => None,
    });
    assert_eq!(code.is_none(), !decisions.harms.is_empty());
    code
}

const NOT_WITH: Option<u32> = Some(Refusal::Weapon as u32);
const HERE: [f32; 3] = [0.0, 0.0, 0.5];

#[test]
fn a_hit_is_with_a_weapon_in_hand_or_logged_or_refused_as_the_owner_says() {
    let start = Instant::now();
    let later = start + Duration::from_secs(1);
    for check in [Check::Off, Check::Log, Check::Refuse] {
        let mut world = world(start);
        let rules = ShotRules { check, ..STRICT };
        assert_eq!(
            refused(&hit(&mut world, (PISTOL, HERE, 1), start, rules)),
            None
        );
        // The first shots with a weapon may be ahead of the pose that shows it.
        let first = hit(&mut world, (RIFLE, HERE, 2), start, rules);
        assert_eq!(refused(&first), None);
        assert!(first.findings.is_empty());
        let unseen = hit(&mut world, (RIFLE, HERE, 3), later, rules);
        let expected = if check == Check::Refuse {
            NOT_WITH
        } else {
            None
        };
        assert_eq!(refused(&unseen), expected);
        assert_eq!(unseen.findings.len(), usize::from(check != Check::Off));
        // Now their game shows it.
        pose(&mut world, 1, holding([0.0; 3], RIFLE), later);
        assert_eq!(
            refused(&hit(&mut world, (RIFLE, HERE, 4), later, rules)),
            None
        );
    }
}

#[test]
fn a_shot_leaves_near_its_shooter_or_where_they_just_were() {
    let start = Instant::now();
    let mut world = world(start);
    let beside = [0.0, 8.0, 0.5];
    let far = hit(&mut world, (PISTOL, beside, 1), start, STRICT);
    assert_eq!(refused(&far), NOT_WITH);
    let log = ShotRules {
        check: Check::Log,
        ..STRICT
    };
    let logged = hit(&mut world, (PISTOL, beside, 2), start, log);
    assert_eq!(refused(&logged), None);
    // At a run, a shot leaves farther from the last pose.
    let running = holding([0.0; 3], PISTOL)
        .with_action(Action {
            velocity: [0.0, 9.0, 0.0],
            ..Action::default()
        })
        .unwrap();
    pose(&mut world, 1, running, start);
    let ahead = hit(&mut world, (PISTOL, beside, 3), start, STRICT);
    assert_eq!(refused(&ahead), None);
    // They moved on, and the shot left where they were a moment ago.
    pose(&mut world, 1, holding([0.0, -9.0, 0.0], PISTOL), start);
    let behind = hit(&mut world, (PISTOL, HERE, 4), start, STRICT);
    assert_eq!(refused(&behind), None);
}

#[test]
fn a_shooter_in_a_vehicle_may_fire_what_no_pose_names_from_its_side() {
    let start = Instant::now();
    let mut world = world(start);
    let seated = holding([0.0; 3], 0)
        .with_action(Action {
            flags: action::IN_VEHICLE,
            ..Action::default()
        })
        .unwrap();
    pose(&mut world, 1, seated, start);
    let rules = ShotRules {
        from_game: Check::Refuse,
        ..STRICT
    };
    hit(&mut world, (RIFLE, HERE, 1), start, rules);
    let later = start + Duration::from_secs(2);
    let turret = hit(&mut world, (RIFLE, [0.0, 14.0, 2.0], 2), later, rules);
    assert_eq!(refused(&turret), None);
}

#[test]
fn only_weapons_the_server_gave_count_when_the_owner_says_so() {
    let start = Instant::now();
    let mut world = world(start);
    let given = |on| FightRule::Given {
        player: 1,
        weapon: PISTOL,
        on,
    };
    let rules = |from_game| ShotRules {
        from_game,
        ..STRICT
    };
    let shot = |world: &mut World<()>, seen, from_game| {
        refused(&hit(world, (PISTOL, HERE, seen), start, rules(from_game)))
    };
    assert_eq!(shot(&mut world, 1, Check::Off), None);
    assert_eq!(shot(&mut world, 2, Check::Log), None);
    assert_eq!(shot(&mut world, 3, Check::Refuse), NOT_WITH);
    world.fight_rules.change("shop", given(true));
    assert_eq!(shot(&mut world, 4, Check::Refuse), None);
    // It is the player's, whatever becomes of the resource that gave it.
    world.fight_rules.stopped("shop");
    assert_eq!(shot(&mut world, 5, Check::Refuse), None);
    world.fight_rules.change("shop", given(false));
    assert_eq!(shot(&mut world, 6, Check::Refuse), NOT_WITH);
}

#[test]
fn a_resource_says_which_weapons_count_how_fast_and_how_far() {
    let start = Instant::now();
    let mut world = world(start);
    let off = ShotRules {
        check: Check::Off,
        from_game: Check::Off,
    };
    let mut seen = 0;
    let mut shot = |world: &mut World<()>, ms| {
        seen += 1;
        let now = start + Duration::from_millis(ms);
        refused(&hit(world, (PISTOL, HERE, seen), now, off))
    };
    let allowed = |weapon, allowed| FightRule::WeaponAllowed { weapon, allowed };
    world.fight_rules.change("arena", allowed(None, false));
    assert_eq!(shot(&mut world, 0), NOT_WITH);
    world
        .fight_rules
        .change("arena", allowed(Some(PISTOL), true));
    assert_eq!(shot(&mut world, 0), None);
    let range = |metres| FightRule::WeaponRange {
        weapon: PISTOL,
        metres,
    };
    world.fight_rules.change("arena", range(Some(30.0)));
    assert_eq!(shot(&mut world, 0), Some(Refusal::Range as u32));
    world.fight_rules.change("arena", range(None));
    let rate = FightRule::WeaponFireRate {
        weapon: PISTOL,
        per_second: Some(2.0),
    };
    world.fight_rules.change("arena", rate);
    // Two seconds' worth at once, as after a stall; then two a second.
    for _ in 0..4 {
        assert_eq!(shot(&mut world, 0), None);
    }
    assert_eq!(shot(&mut world, 0), NOT_WITH);
    assert_eq!(shot(&mut world, 500), None);
    // All of it goes with the resource.
    world.fight_rules.stopped("arena");
    assert_eq!(shot(&mut world, 500), None);
    assert_eq!(world.fight_rules, crate::world::fights::Rules::default());
}

#[test]
fn the_pellets_of_one_shot_are_one() {
    let start = Instant::now();
    let mut world = world(start);
    let rate = FightRule::WeaponFireRate {
        weapon: PISTOL,
        per_second: Some(1.0),
    };
    world.fight_rules.change("arena", rate);
    for _ in 0..8 {
        let pellet = hit(&mut world, (PISTOL, HERE, 7), start, STRICT);
        assert_eq!(refused(&pellet), None);
    }
}
