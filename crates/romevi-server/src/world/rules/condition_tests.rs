// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A player's condition, invincible and frozen: kept, told to their game alone, and what no
//! longer hurts them.
use std::time::{Duration, Instant};

use romevi_script::Blast;
use romevi_session::state::Sync;
use romevi_session::{PlayerId, Transform};

use crate::world::World;
use crate::world::entities::Lifetimes;
use crate::world::rules::blasts::Timing;
use crate::world::rules::tests::{member, moment, names, orders_to, world};

#[test]
fn condition_is_ordered_to_the_player_s_game_alone_on_change_and_kept_with_the_seat() {
    use romevi_session::entity::player_flag::{FROZEN, INVINCIBLE};
    use romevi_session::order::{Condition, Order};
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let one = PlayerId::new(1);
    let decisions = world.set_player_condition(one, INVINCIBLE, true).unwrap();
    assert_eq!(
        decisions.orders,
        [(one, Order::Condition(Condition { flags: INVINCIBLE }))]
    );
    // The same again changes nothing and orders nothing.
    let again = world.set_player_condition(one, INVINCIBLE, true).unwrap();
    assert!(again.orders.is_empty());
    let frozen = world.set_player_condition(one, FROZEN, true).unwrap();
    assert_eq!(orders_to(&frozen, 1), ["condition"]);
    assert_eq!(world.player_condition(one), INVINCIBLE | FROZEN);
    // A respawn and a `RESUME` keep it; a new push stream is told it again.
    world.despawned(one);
    assert!(world.placed(one, Transform::new([2.0, 0.0, 0.0], 0.0).unwrap(), now));
    world.seats.get_mut(&one).unwrap().restart((), 7, now);
    assert_eq!(
        world.condition_order(one),
        Some(Order::Condition(Condition {
            flags: INVINCIBLE | FROZEN
        }))
    );
    assert_eq!(world.condition_order(PlayerId::new(2)), None);
    // Gone with the seat.
    world.remove(one);
    assert_eq!(world.player_condition(one), 0);
    assert!(world.set_player_condition(one, FROZEN, false).is_err());
}

#[test]
fn condition_never_sets_a_moving_player_back() {
    use romevi_session::entity::player_flag::{FROZEN, INVINCIBLE};
    use romevi_session::order::{Condition, Order};
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let one = PlayerId::new(1);
    // Running east, a metre every tenth of a second; what the server keeps after each sample.
    let run = |world: &mut World<()>, sequence: u32| {
        let at = f32::from(u16::try_from(sequence).unwrap());
        let sync = Sync {
            epoch: world.world_epoch,
            sequence,
            ack: 0,
            base: 0,
            sample: Some(romevi_session::state::Packed::pack(
                Transform::new([at, 0.0, 0.0], 0.0).unwrap(),
            )),
            reports: Vec::new(),
        };
        let later = now + Duration::from_millis(100) * sequence;
        let synced = world
            .take_sync(
                one,
                &sync,
                moment(later),
                Default::default(),
                Lifetimes::default,
            )
            .unwrap();
        // Nothing for their game: no place, no body, no correction.
        assert!(synced.decisions.orders.is_empty() && synced.decisions.everyone.is_empty());
        world.pose(one).unwrap().position()[0]
    };
    assert_eq!(run(&mut world, 2), 2.0);
    for (flag, on) in [(FROZEN, true), (INVINCIBLE, true), (FROZEN, false)] {
        let decisions = world.set_player_condition(one, flag, on).unwrap();
        // The one targeted order to their own game, and nothing else: their body stays theirs.
        let flags = world.player_condition(one);
        assert_eq!(
            decisions.orders,
            [(one, Order::Condition(Condition { flags }))]
        );
        assert!(decisions.everyone.is_empty() && decisions.worlds.is_empty());
    }
    // The next samples go on from where their game has them.
    assert_eq!(run(&mut world, 3), 3.0);
    assert_eq!(run(&mut world, 4), 4.0);
}

#[test]
fn fights_an_invincible_player_refuses_a_hit_and_takes_no_blast_but_a_resource_s_health_counts() {
    use romevi_session::entity::player_flag::INVINCIBLE;
    use romevi_session::order::Order;
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let two = PlayerId::new(2);
    world.set_player_condition(two, INVINCIBLE, true).unwrap();
    let claim = crate::world::fights::Claim {
        seen: 10_000,
        weapon: 0x6370_1876,
        origin: [0.0, 0.0, 1.0],
        direction: [1.0, 0.0, 0.0],
        hit: Some(romevi_session::packet::Hit {
            target: 2,
            point: [1.0, 0.0, 1.0],
            bone: 0,
        }),
        shooter: None,
        pull: 0,
    };
    let decisions = world
        .shot(
            &member(1),
            claim,
            moment(now),
            (200, &Default::default(), Default::default()),
        )
        .unwrap();
    assert!(decisions.harms.is_empty());
    let refused = decisions.orders.iter().find_map(|(to, order)| match order {
        Order::Refused(refused) if to.get() == 1 => Some(refused.code),
        _ => None,
    });
    assert_eq!(
        refused,
        Some(crate::world::fights::Refusal::Invincible as u32)
    );
    // An explosion beside both hurts the other only.
    let timing = Timing {
        moment: moment(now),
        window: 200,
        sight: Default::default(),
        claims: Default::default(),
    };
    let blast = Blast::Explode {
        at: [0.5, 0.0, 0.0],
        kind: 0,
        scale: 1.0,
        owner: None,
    };
    let decisions = world.blast_order("arena", blast, timing);
    let victims: Vec<u64> = decisions
        .harms
        .iter()
        .map(|harm| harm.victim.get())
        .collect();
    assert_eq!(victims, [1]);
    // A harm taken before they were made invincible is neither asked about nor dealt.
    let harm = crate::world::rules::harm::hit(two, PlayerId::new(1), (1, 0), (50.0, 0));
    assert!(world.harm_asked(&harm).is_none());
    assert!(world.harm(&harm, now).orders.is_empty());
    // A resource's health still counts: 0 kills.
    let decisions = world.set_player_health(two, 0.0, now).unwrap();
    assert_eq!(names(&decisions.resources), ["romevi:playerDied"]);
}
