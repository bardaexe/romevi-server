// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Shots and aiming as the world's rules decide them: the shot notice for a miss and a hit (none
//! past the rate, none for a ped's shot), the aim claim taken or refused, and let go by each
//! ending, with one hook per change.
use std::time::Instant;

use romevi_session::entity::status;
use romevi_session::packet::Hit;
use romevi_session::{Action, Error, Gait, PlayerId, Transform, action};

use super::tests::{LIMITS, MODEL, member, moment, names, world};
use crate::world::World;
use crate::world::fights::Claim;
use crate::world::fights::aim::{MAX_AIM_DISTANCE, PLAYER_AIMING_AT};
use crate::world::routing::Sky;

fn claim(hit: Option<Hit>, shooter: Option<u32>) -> Claim {
    Claim {
        seen: 0,
        weapon: 7,
        origin: [0.0, 0.0, 1.0],
        direction: [1.0, 0.0, 0.0],
        hit,
        shooter,
        pull: 0,
    }
}

/// Player `id` stands at `at`, aiming or not.
fn pose(world: &mut World<()>, id: u64, at: [f32; 3], aiming: bool) {
    let flags = if aiming { action::AIMING } else { 0 };
    let pose = Transform::new(at, 0.0)
        .unwrap()
        .with_action(Action {
            velocity: [0.0; 3],
            gait: Gait::default(),
            flags,
        })
        .unwrap();
    let motion = world
        .players
        .get_mut(&PlayerId::new(id))
        .unwrap()
        .motion
        .as_mut();
    motion.unwrap().transform = Some(pose);
}

/// What `Player.OnAimingAt` heard: each change's target and previous.
fn aims(
    decisions: &crate::world::decisions::Decisions,
) -> Vec<(serde_json::Value, serde_json::Value)> {
    decisions
        .resources
        .iter()
        .filter(|(_, event)| event.name == PLAYER_AIMING_AT)
        .map(|(_, event)| (event.args[1].clone(), event.args[2].clone()))
        .collect()
}

#[test]
fn every_shot_of_the_player_s_own_is_heard_before_it_is_judged() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])], now);
    let missed = world
        .shot(
            &member(1),
            claim(None, None),
            moment(now),
            (200, &Default::default(), Default::default()),
        )
        .unwrap();
    assert_eq!(names(&missed.resources), ["romevi:playerShot"]);
    let shot = &missed.resources[0].1.args[0];
    assert!(shot["target"].is_null() && shot["position"].is_null());
    assert_eq!(shot["weapon"], 7);
    assert_eq!(shot["hit"], false);
    let hit = Hit {
        target: 2,
        point: [5.0, 0.0, 1.0],
        bone: 0,
    };
    let struck = world
        .shot(
            &member(1),
            claim(Some(hit), None),
            moment(now),
            (200, &Default::default(), Default::default()),
        )
        .unwrap();
    let heard = &struck.resources[0];
    assert_eq!(heard.1.name, "romevi:playerShot");
    assert_eq!(heard.0, 1);
    assert_eq!(heard.1.args[0]["target"], 2);
    assert_eq!(heard.1.args[0]["hit"], true);
    assert_eq!(
        heard.1.args[0]["position"],
        serde_json::json!([5.0, 0.0, 1.0])
    );
    // A shared ped's shot is the ped's, not the player's.
    let (ped, _) = world
        .create_ped("gang", MODEL, ([1.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    let by_ped = world.shot(
        &member(1),
        claim(None, Some(ped.get())),
        moment(now),
        (200, &Default::default(), Default::default()),
    );
    assert!(
        !by_ped
            .unwrap()
            .resources
            .iter()
            .any(|(_, event)| event.name == "romevi:playerShot")
    );
    // Past what any weapon fires: refused, and not heard.
    let mut refused = false;
    for _ in 0..crate::world::fights::MAX_SHOTS_PER_SECOND * 2 {
        refused |= matches!(
            world.shot(
                &member(1),
                claim(None, None),
                moment(now),
                (200, &Default::default(), Default::default())
            ),
            Err(Error::Rate)
        );
    }
    assert!(refused);
}

#[test]
fn an_aim_claim_is_taken_near_and_in_the_bucket_and_each_change_heard_once() {
    let now = Instant::now();
    let far = MAX_AIM_DISTANCE + 10.0;
    let mut world = world(
        &[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0]), (3, [far, 0.0, 0.0])],
        now,
    );
    pose(&mut world, 1, [0.0; 3], true);
    let one = PlayerId::new(1);
    let taken = world.aim_claim(&member(1), Some(2), false).unwrap();
    assert_eq!(
        aims(&taken),
        [(serde_json::json!(2), serde_json::Value::Null)]
    );
    assert_eq!(world.aim_target(one), Some(2));
    // The same again: no hook.
    assert!(aims(&world.aim_claim(&member(1), Some(2), false).unwrap()).is_empty());
    // Too far, unknown: taken as nothing.
    assert_eq!(
        aims(&world.aim_claim(&member(1), Some(3), false).unwrap()),
        [(serde_json::Value::Null, serde_json::json!(2))]
    );
    assert!(aims(&world.aim_claim(&member(1), Some(99), false).unwrap()).is_empty());
    assert!(aims(&world.aim_claim(&member(1), Some(1_048_999), false).unwrap()).is_empty());
    // Another bucket.
    world
        .set_player_bucket(PlayerId::new(2), 4, (Sky::NOON, now))
        .unwrap();
    world.aim_claim(&member(1), Some(2), false).unwrap();
    assert_eq!(world.aim_target(one), None);
    // A stranger's claim is refused.
    let stranger = crate::world::roster::Requester {
        id: one,
        connection: 7,
    };
    assert!(matches!(
        world.aim_claim(&stranger, Some(2), false),
        Err(Error::Key)
    ));
}

#[test]
fn an_aim_is_let_go_when_they_stop_aiming_die_or_the_target_goes() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])], now);
    let one = PlayerId::new(1);
    pose(&mut world, 1, [0.0; 3], true);
    world.aim_claim(&member(1), Some(2), false).unwrap();
    assert!(aims(&world.settle_aim(one)).is_empty());
    pose(&mut world, 1, [0.0; 3], false);
    assert_eq!(aims(&world.settle_aim(one)).len(), 1);
    assert_eq!(world.aim_target(one), None);
    // Aiming at a ped that dies is kept; one that is deleted is let go.
    pose(&mut world, 1, [0.0; 3], true);
    let (ped, _) = world
        .create_ped("gang", MODEL, ([3.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    world
        .aim_claim(&member(1), Some(u64::from(ped.get())), false)
        .unwrap();
    world.entities.get_mut(ped).unwrap().body.flags |= status::DESTROYED;
    assert!(aims(&world.settle_aim(one)).is_empty());
    world.delete_entity(ped).unwrap();
    assert_eq!(aims(&world.settle_aim(one)).len(), 1);
    // Their own death lets go, and a dead player's claim is taken as nothing.
    world.aim_claim(&member(1), Some(2), false).unwrap();
    world.set_player_health(one, 0.0, now).unwrap();
    assert_eq!(aims(&world.settle_aim(one)).len(), 1);
    assert!(aims(&world.aim_claim(&member(1), Some(2), false).unwrap()).is_empty());
}

#[test]
fn a_ray_of_no_numbers_and_a_spectator_s_shot_are_not_heard() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let sight = (200, &Default::default(), Default::default());
    let mut bad = claim(None, None);
    bad.origin[0] = f32::NAN;
    let decisions = world.shot(&member(1), bad, moment(now), sight).unwrap();
    assert!(decisions.resources.is_empty());
    let feed = crate::world::spectators::Feed::Point {
        at: [0.0; 3],
        look: None,
    };
    world
        .spectate(PlayerId::new(1), "arena", feed, false)
        .unwrap();
    let decisions = world
        .shot(&member(1), claim(None, None), moment(now), sight)
        .unwrap();
    assert!(decisions.resources.is_empty());
}
