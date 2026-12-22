// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Fastening players (`player:AttachTo`) as the world's rules decide it: every refusal, every
//! ending with its hook's reason, the seat a fastened player's game asks for, the order's
//! audience and the retell, and the motion check of a carried player.
use std::time::Instant;

use romevi_session::entity::{EntityId, status};
use romevi_session::order::{Fastened, Fastening};
use romevi_session::state::{Packed, Sync};
use romevi_session::{Order, PlayerId, Transform};

use super::tests::{LIMITS, MODEL, member, moment, names, world};
use crate::world::World;
use crate::world::decisions::Decisions;
use crate::world::entities::{Lifetimes, Refusal};
use crate::world::fastenings::{Ended, How};
use crate::world::routing::Sky;
use crate::world::vehicles::Pending;

/// Fastened at the chest, half a metre in front.
const HOW: How = How {
    bone: 0x0000_5C01,
    offset: [0.0, 0.5, 0.0],
    rotation: [0.0, 0.0, 180.0],
    collision: false,
};

/// What `Player.OnDetached` heard: the reason of each.
fn reasons(decisions: &Decisions) -> Vec<String> {
    decisions
        .resources
        .iter()
        .filter(|(_, event)| event.name == crate::world::fastenings::PLAYER_DETACHED)
        .map(|(_, event)| event.args[2].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn attach(world: &mut World<()>, subject: u64, target: u64) -> Result<Decisions, &'static str> {
    world.attach_player(PlayerId::new(subject), target, HOW, false)
}

#[test]
fn attaching_is_refused_for_each_reason_and_told_to_every_game() {
    let now = Instant::now();
    let mut world = world(
        &[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0]), (3, [90.0, 0.0, 0.0])],
        now,
    );
    assert_eq!(attach(&mut world, 9, 2).err(), Some("gone"));
    assert_eq!(attach(&mut world, 1, 9).err(), Some("gone"));
    assert_eq!(attach(&mut world, 1, 1).err(), Some("invalid"));
    assert_eq!(attach(&mut world, 1, 3).err(), Some("too-far"));
    let entity = u64::from(romevi_session::entity::ENTITY_BASE) + 5;
    assert_eq!(attach(&mut world, 1, entity).err(), Some("gone"));
    world.seats.get_mut(&PlayerId::new(2)).unwrap().loaded = None;
    assert_eq!(attach(&mut world, 1, 2).err(), Some("not-spawned"));
    world.seats.get_mut(&PlayerId::new(2)).unwrap().loaded = Some(world.world_epoch);
    world
        .set_player_bucket(PlayerId::new(2), 4, (Sky::NOON, now))
        .unwrap();
    assert_eq!(attach(&mut world, 1, 2).err(), Some("bucket"));
    world
        .set_player_bucket(PlayerId::new(2), 0, (Sky::NOON, now))
        .unwrap();
    let decisions = attach(&mut world, 1, 2).unwrap();
    let told = Order::Fastened(Fastened {
        all: vec![Fastening {
            subject: 1,
            target: 2,
            bone: HOW.bone,
            offset: HOW.offset,
            rotation: HOW.rotation,
            collision: false,
        }],
    });
    assert_eq!(decisions.everyone, std::slice::from_ref(&told));
    assert!(decisions.orders.is_empty());
    assert_eq!(world.fastened_to(PlayerId::new(1)), Some((2, HOW)));
    assert_eq!(world.fastened_from(2), [1]);
    // The target fastened to the subject would be a cycle.
    assert_eq!(attach(&mut world, 2, 1).err(), Some("invalid"));
}

#[test]
fn a_dead_target_is_refused_and_a_target_that_dies_lets_go() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let (ped, _) = world
        .create_ped("escort", MODEL, ([1.0, 0.0, 0.0], 0.0), LIMITS)
        .unwrap();
    let ped_id = u64::from(ped.get());
    attach(&mut world, 1, ped_id).unwrap();
    world.entities.get_mut(ped).unwrap().body.flags |= status::DESTROYED;
    assert_eq!(attach(&mut world, 2, ped_id).err(), Some("dead"));
    let settled = world.settle_fastening(PlayerId::new(1), now);
    assert_eq!(reasons(&settled), ["target-died"]);
    assert_eq!(settled.resources[0].1.args[1], ped_id);
    assert_eq!(settled.everyone, [Order::Fastened(Fastened::default())]);
    assert_eq!(world.fastened_to(PlayerId::new(1)), None);
}

#[test]
fn each_ending_is_heard_with_its_reason() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let one = PlayerId::new(1);
    attach(&mut world, 1, 2).unwrap();
    assert_eq!(world.settle_fastening(one, now).resources.len(), 0);
    let ended = world.detach_player(one, Ended::Detached, now).unwrap();
    assert_eq!(reasons(&ended), ["detached"]);
    assert!(world.detach_player(one, Ended::Detached, now).is_none());
    for ended in [Ended::Spawned, Ended::Moved] {
        attach(&mut world, 1, 2).unwrap();
        let decisions = world.detach_player(one, ended, now).unwrap();
        assert_eq!(reasons(&decisions), [ended.word()]);
    }
    attach(&mut world, 1, 2).unwrap();
    world
        .set_player_bucket(PlayerId::new(2), 4, (Sky::NOON, now))
        .unwrap();
    assert_eq!(reasons(&world.settle_fastening(one, now)), ["bucket"]);
    world
        .set_player_bucket(PlayerId::new(2), 0, (Sky::NOON, now))
        .unwrap();
    attach(&mut world, 1, 2).unwrap();
    world.remove(PlayerId::new(2));
    let gone = world.settle_fastening(one, now);
    assert_eq!(reasons(&gone), ["target-gone"]);
    // The target is gone: the hook hears nil for it.
    assert!(gone.resources[0].1.args[1].is_null());
}

#[test]
fn the_fastened_player_leaving_ends_it_without_the_hook_and_their_death_keeps_it() {
    let now = Instant::now();
    let mut world = world(
        &[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0]), (3, [2.0, 0.0, 0.0])],
        now,
    );
    attach(&mut world, 1, 2).unwrap();
    // Their own death does not let them go (carrying the downed).
    world.set_player_health(PlayerId::new(1), 0.0, now).unwrap();
    assert!(
        world
            .settle_fastening(PlayerId::new(1), now)
            .resources
            .is_empty()
    );
    assert!(world.fastened_to(PlayerId::new(1)).is_some());
    world.remove(PlayerId::new(1));
    let told = world.settle_fastening(PlayerId::new(3), now);
    assert!(told.resources.is_empty());
    assert_eq!(told.everyone, [Order::Fastened(Fastened::default())]);
    assert!(world.fastenings.is_empty());
}

#[test]
fn a_fastened_player_s_game_takes_no_seat_and_their_motion_is_carried() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    attach(&mut world, 1, 2).unwrap();
    let seat = Pending::Seat {
        player: member(1).id,
        connection: member(1).connection,
        entity: EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE)).unwrap(),
        seat: -1,
    };
    let (asked, decisions) = world.ask(seat, moment(now));
    assert!(asked.is_none());
    let refused = decisions.orders.iter().any(
        |(_, order)| matches!(order, Order::Seat(seat) if seat.code == Refusal::Attached as u32),
    );
    assert!(refused);
    // Carried 500 m in an instant: the motion check takes it.
    let far = Transform::new([500.0, 0.0, 0.0], 0.0).unwrap();
    let sync = Sync {
        epoch: world.world_epoch,
        sequence: 2,
        ack: 0,
        base: 0,
        sample: Some(Packed::pack(far)),
        reports: Vec::new(),
    };
    world
        .take_sync(
            PlayerId::new(1),
            &sync,
            moment(now),
            Default::default(),
            Lifetimes::default,
        )
        .unwrap();
    let at = world.pose(PlayerId::new(1)).unwrap().position();
    assert_eq!(at, [500.0, 0.0, 0.0]);
    assert!(names(&decisions.resources).is_empty());
}

/// Player `id`'s game says it is at `x` metres east, sample `sequence`, a tenth of a second
/// apart from `now` on: where the server has them after it. Their game is told nothing back.
fn sample(world: &mut World<()>, now: Instant, id: u64, sequence: u32, x: f32) -> f32 {
    let sync = Sync {
        epoch: world.world_epoch,
        sequence,
        ack: 0,
        base: 0,
        sample: Some(Packed::pack(Transform::new([x, 0.0, 0.0], 0.0).unwrap())),
        reports: Vec::new(),
    };
    let later = now + std::time::Duration::from_millis(100) * sequence;
    let synced = world
        .take_sync(
            PlayerId::new(id),
            &sync,
            moment(later),
            Default::default(),
            Lifetimes::default,
        )
        .unwrap();
    // No place, no body, no correction for any game.
    assert!(
        synced.decisions.orders.is_empty(),
        "{:?}",
        synced.decisions.orders
    );
    world.pose(PlayerId::new(id)).unwrap().position()[0]
}

#[test]
fn attaching_and_letting_go_never_set_a_moving_player_back() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])], now);
    assert_eq!(sample(&mut world, now, 1, 2, 1.0), 1.0);
    // Attached: the one `fastened` order, no order to either game alone, no world resent.
    let attached = attach(&mut world, 1, 2).unwrap();
    assert!(attached.orders.is_empty() && attached.worlds.is_empty());
    assert!(matches!(attached.everyone.as_slice(), [Order::Fastened(_)]));
    // Carried to the target and along with it: each place their game says is kept.
    assert_eq!(sample(&mut world, now, 1, 3, 5.5), 5.5);
    assert_eq!(sample(&mut world, now, 1, 4, 9.5), 9.5);
    // The target runs on, and is never set back either.
    assert_eq!(sample(&mut world, now, 2, 2, 9.0), 9.0);
    let detached = world
        .detach_player(PlayerId::new(1), Ended::Detached, now)
        .unwrap();
    assert!(detached.orders.is_empty() && detached.worlds.is_empty());
    assert!(matches!(detached.everyone.as_slice(), [Order::Fastened(_)]));
    // Let go where they are: the next samples go on from there.
    assert_eq!(sample(&mut world, now, 1, 5, 10.0), 10.0);
    assert_eq!(sample(&mut world, now, 1, 6, 11.0), 11.0);
}

#[test]
fn a_player_is_carried_or_fastened_never_both() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [1.0, 0.0, 0.0])], now);
    let (one, two) = (PlayerId::new(1), PlayerId::new(2));
    // Attaching the carried player, or the carrier to them, ends the carry.
    for subject in [2, 1] {
        world.carry(one, two, "rescue", false).unwrap();
        let decisions = attach(&mut world, subject, 3 - subject).unwrap();
        assert!(world.carry_of(one).is_none());
        assert_eq!(names(&decisions.resources), ["romevi:carryEnded"]);
        // A carry lets go what holds the body it moves.
        world.carry(one, two, "rescue", false).unwrap();
        let decisions = world.unfasten_for_carry(one, two, now);
        assert_eq!(reasons(&decisions), ["detached"]);
        assert!(world.fastened_to(PlayerId::new(subject)).is_none());
        world.drop_carry(one).unwrap();
    }
}
