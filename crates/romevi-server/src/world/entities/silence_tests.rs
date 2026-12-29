// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One rule for every kind: what its game is silent about goes to another game or waits
//! ([`super::silence`]). [`every_kind`] goes through every code a kind may have, so a kind added
//! later is put to the same test without a word here.

use std::time::{Duration, Instant};

use romevi_session::entity::{Body, EntityId, Kind, ObjectDetail, PackedBody, Report, Role};
use romevi_session::entity::{Detail, Take, object_flag, status, take};
use romevi_session::inputs::Inputs;
use romevi_session::{DRIVER, PlayerId};

use super::silence::{ENOUGH, PASSED_OVER, TAKING_UP, UNREPORTED};
use super::*;

const A: PlayerId = PlayerId::new(1);
const B: PlayerId = PlayerId::new(2);
/// The time between two reports, and between two rounds here.
const EVERY: Duration = Duration::from_millis(500);
const SPEED: [f32; 3] = [3.0, 0.0, 0.0];

/// Every kind the protocol has: a new one is among them by itself.
fn every_kind() -> Vec<Kind> {
    let kinds: Vec<Kind> = (0..=u8::MAX).filter_map(Kind::from_code).collect();
    assert!(kinds.len() >= 3);
    kinds
}

fn there(id: PlayerId, x: f32) -> Presence {
    Presence {
        id,
        position: Some([x, 0.0, 0.0]),
        active: true,
    }
}

/// The registry with a clock, the players there and the number of their last sync.
struct World {
    registry: Registry,
    now: Instant,
    players: Vec<Presence>,
    sequence: u32,
}

impl World {
    fn new(players: &[Presence]) -> Self {
        Self {
            registry: Registry::default(),
            now: Instant::now(),
            players: players.to_vec(),
            sequence: 0,
        }
    }

    /// One of `kind` a resource made in mid-air, on its way.
    fn make(&mut self, kind: Kind) -> EntityId {
        let body = Body {
            velocity: SPEED,
            engine: 150.0,
            ..Body::at([0.0, 0.0, 40.0], 90.0)
        };
        self.registry
            .create(kind, 7, &body, Origin::Resource("test".into()))
            .unwrap()
    }

    /// `player`'s game says how `id` is.
    fn says(&mut self, player: PlayerId, id: EntityId, x: f32) -> bool {
        self.sequence += 1;
        let entity = self.registry.get(id).unwrap();
        let body = Body {
            position: [x, 0.0, 40.0],
            velocity: SPEED,
            ..entity.body.unpack().unwrap()
        };
        let report = Report {
            id,
            generation: entity.generation,
            body: PackedBody::pack(&body).unwrap(),
        };
        let receipt = bounds::Receipt {
            now: self.now,
            player: None,
            rules: ReportRules {
                place: crate::world::checks::Check::Off,
                repair: crate::world::checks::Check::Off,
            },
        };
        let from = (player, self.sequence);
        self.registry.report_within(from, &report, &receipt).taken
    }

    fn round(&mut self) {
        self.registry
            .maintain(self.now, &self.players, None::<Duration>);
    }

    /// `time` goes by, `speaks` saying how what they simulate is every [`EVERY`].
    fn pass(&mut self, time: Duration, speaks: &[(PlayerId, EntityId)]) {
        let end = self.now + time;
        while self.now < end {
            self.now += EVERY;
            for (player, id) in speaks {
                let x = self.registry.get(*id).unwrap().position()[0];
                self.says(*player, *id, x);
            }
            self.round();
        }
    }

    fn holder(&self, id: EntityId) -> Option<PlayerId> {
        self.registry.get(id).unwrap().simulator
    }

    fn body(&self, id: EntityId) -> Body {
        self.registry.get(id).unwrap().body.unpack().unwrap()
    }
}

#[test]
fn one_its_game_speaks_of_stays_with_it_however_still_it_is() {
    for kind in every_kind() {
        let mut world = World::new(&[there(A, 5.0), there(B, 20.0)]);
        let id = world.make(kind);
        world.round();
        assert_eq!(world.holder(id), Some(A), "{kind:?}");
        world.pass(Duration::from_secs(60), &[(A, id)]);
        assert_eq!(world.holder(id), Some(A), "{kind:?}");
    }
}

#[test]
fn a_silent_game_loses_it_to_another_near_it_which_goes_on_as_fast() {
    for kind in every_kind() {
        let mut world = World::new(&[there(A, 5.0), there(B, 20.0)]);
        let id = world.make(kind);
        world.round();
        assert!(world.says(A, id, 1.0));
        // Not at once: a line stands still sometimes.
        world.pass(UNREPORTED, &[]);
        assert_eq!(world.holder(id), Some(A), "{kind:?}");
        let old = world.registry.get(id).unwrap().generation;
        world.pass(EVERY, &[]);
        assert_eq!(world.holder(id), Some(B), "{kind:?}");
        let body = world.body(id);
        assert_eq!((body.position[0], body.velocity), (1.0, SPEED), "{kind:?}");
        assert_eq!(body.engine, 150.0);
        assert_ne!(world.registry.get(id).unwrap().generation, old);
        // The old one is back and says where it has it: not taken, and it stays with the new one.
        assert!(!world.says(A, id, 99.0), "{kind:?}");
        world.pass(Duration::from_secs(20), &[(B, id)]);
        assert_eq!(world.holder(id), Some(B), "{kind:?}");
        assert_eq!(world.body(id).position[0], 1.0);
    }
}

#[test]
fn with_no_other_game_it_waits_whole_and_goes_on_when_one_comes() {
    for kind in every_kind() {
        let mut world = World::new(&[there(A, 5.0)]);
        let id = world.make(kind);
        world.round();
        world.says(A, id, 1.0);
        world.pass(UNREPORTED + EVERY, &[]);
        assert_eq!(world.holder(id), None, "{kind:?}");
        let entity = world.registry.get(id).unwrap();
        assert!(entity.waits(), "{kind:?}");
        let body = world.body(id);
        // In mid-air, where it was, turned as it was, with no speed.
        assert_eq!(body.position, [1.0, 0.0, 40.0], "{kind:?}");
        assert_eq!((body.rotation[2], body.engine), (90.0, 150.0));
        assert_eq!(body.velocity, [0.0; 3], "{kind:?}");
        // Another game comes: it has it whole, as fast as it was.
        world.players.push(there(B, 30.0));
        world.now += EVERY;
        world.round();
        assert_eq!(world.holder(id), Some(B), "{kind:?}");
        assert_eq!(world.body(id).velocity, SPEED, "{kind:?}");
        assert_eq!(world.body(id).position, [1.0, 0.0, 40.0]);
    }
}

#[test]
fn a_game_that_never_speaks_is_asked_ever_more_rarely() {
    for kind in every_kind() {
        let mut world = World::new(&[there(A, 5.0)]);
        let id = world.make(kind);
        world.round();
        // It was given: its model may have to load.
        world.pass(TAKING_UP, &[]);
        assert_eq!(world.holder(id), Some(A), "{kind:?}");
        world.pass(EVERY, &[]);
        assert_eq!(world.holder(id), None, "{kind:?}");
        // Given again after a while, taken again, and the next while is longer.
        world.pass(PASSED_OVER, &[]);
        assert_eq!(world.holder(id), Some(A), "{kind:?}");
        world.pass(TAKING_UP + EVERY, &[]);
        world.pass(PASSED_OVER, &[]);
        assert_eq!(world.holder(id), None, "{kind:?}");
        world.pass(PASSED_OVER, &[]);
        assert_eq!(world.holder(id), Some(A), "{kind:?}");
        // Once it speaks it keeps it.
        world.pass(Duration::from_secs(30), &[(A, id)]);
        assert_eq!(world.holder(id), Some(A), "{kind:?}");
    }
}

#[test]
fn a_full_car_goes_and_waits_with_everyone_in_it() {
    let mut world = World::new(&[there(A, 5.0), there(B, 20.0)]);
    let car = world.make(Kind::Vehicle);
    let people: Vec<EntityId> = (0..4).map(|_| world.make(Kind::Ped)).collect();
    for (seat, ped) in (DRIVER..).zip(&people) {
        world.registry.sit_ped(*ped, car, seat, world.now).unwrap();
    }
    world.round();
    world.says(A, car, 1.0);
    // The car alone is spoken of: the people are where it is.
    world.pass(Duration::from_secs(20), &[(A, car)]);
    let all = |world: &World| -> Vec<Option<PlayerId>> {
        std::iter::once(&car)
            .chain(&people)
            .map(|id| world.holder(*id))
            .collect()
    };
    assert_eq!(all(&world), [Some(A); 5]);
    world.pass(UNREPORTED + EVERY, &[]);
    assert_eq!(all(&world), [Some(B); 5]);
    // And with nobody left it waits, everyone in their seat.
    world.players.clear();
    world.pass(EVERY, &[]);
    assert_eq!(all(&world), [None; 5]);
    assert_eq!(world.registry.get(car).unwrap().seats.len(), 4);
    assert_eq!(world.body(car).velocity, [0.0; 3]);
}

#[test]
fn a_boat_that_waits_keeps_its_engine_and_lets_its_controls_go_meanwhile() {
    let mut world = World::new(&[there(A, 5.0)]);
    let boat = world.make(Kind::Vehicle);
    let inputs = Inputs {
        throttle: 1.0,
        ..Inputs::default()
    };
    world
        .registry
        .decide_body(boat, |body| {
            body.flags |= status::ENGINE;
            body.inputs = inputs;
        })
        .unwrap();
    world.players.clear();
    world.round();
    let body = world.body(boat);
    assert_eq!((body.velocity, body.inputs), ([0.0; 3], Inputs::default()));
    assert!(body.flags & status::ENGINE != 0);
    world.players.push(there(B, 10.0));
    world.now += EVERY;
    world.round();
    let body = world.body(boat);
    assert_eq!((body.velocity, body.inputs.throttle), (SPEED, 1.0));
}

#[test]
fn a_player_s_own_car_stands_still_and_stays_theirs() {
    let mut world = World::new(&[there(A, 0.0), there(B, 20.0)]);
    let car = world.make(Kind::Vehicle);
    world
        .registry
        .sit(A, car, DRIVER, None, true, world.now)
        .unwrap();
    world.round();
    assert!(world.says(A, car, 1.0));
    let generation = world.registry.get(car).unwrap().generation;
    world.pass(UNREPORTED + EVERY, &[]);
    assert_eq!(world.holder(car), Some(A));
    assert_eq!(world.body(car).velocity, [0.0; 3]);
    // Heard again it drives on, with no hand-over between.
    assert!(world.says(A, car, 2.0));
    let entity = world.registry.get(car).unwrap();
    assert_eq!(entity.generation, generation);
    assert_eq!(world.body(car).velocity, SPEED);
}

#[test]
fn a_speed_a_resource_sets_while_it_waits_is_what_it_goes_on_with() {
    let mut world = World::new(&[]);
    let id = world.make(Kind::Object);
    world.round();
    let set = |world: &mut World, velocity: [f32; 3]| {
        let take = Take::parts(take::VELOCITY);
        let edit = |body: &mut Body| body.velocity = velocity;
        world.registry.change(id, take, edit).unwrap();
        world.round();
    };
    set(&mut world, [0.0, 9.0, 0.0]);
    assert_eq!(world.body(id).velocity, [0.0; 3]);
    set(&mut world, [0.0; 3]);
    world.players.push(there(A, 10.0));
    world.now += EVERY;
    world.round();
    assert_eq!(world.holder(id), Some(A));
    assert_eq!(world.body(id).velocity, [0.0; 3]);
}

#[test]
fn what_nobody_simulates_does_not_wait() {
    let mut registry = Registry::default();
    let frozen = |role, flags| {
        Detail::Object(ObjectDetail {
            // A door is named by its hash.
            door: u32::from(role == Role::Door),
            ..ObjectDetail::new(role, flags)
        })
    };
    for detail in [
        frozen(Role::Prop, object_flag::FROZEN),
        frozen(Role::Door, 0),
        frozen(Role::Pickup, 0),
    ] {
        let origin = Origin::Resource("test".into());
        let id = registry
            .create_with(Kind::Object, 7, &Body::at([0.0; 3], 0.0), origin, detail)
            .unwrap();
        assert!(!registry.get(id).unwrap().waits());
    }
}

#[test]
fn a_server_that_stood_still_takes_no_game_for_silent() {
    for kind in every_kind() {
        let mut world = World::new(&[there(A, 5.0), there(B, 20.0)]);
        let id = world.make(kind);
        world.round();
        world.pass(Duration::from_secs(2), &[(A, id)]);
        // A minute's stall, then a round before A's sync is read.
        world.now += Duration::from_secs(60);
        world.round();
        assert_eq!(world.holder(id), Some(A), "{kind:?}");
        assert!(world.says(A, id, 1.0), "{kind:?}");
        // One that is silent all the same is found out, only later.
        world.pass(UNREPORTED + EVERY, &[]);
        assert_eq!(world.holder(id), Some(B), "{kind:?}");
    }
}

#[test]
fn the_streets_are_not_spread_to_a_game_that_was_silent() {
    let mut world = World::new(&[there(A, 5.0), there(B, 20.0)]);
    let walkers: Vec<EntityId> = (0..8)
        .map(|_| {
            let body = Body::at([10.0, 0.0, 0.0], 0.0);
            world
                .registry
                .create(Kind::Ped, 7, &body, Origin::Street(A))
                .unwrap()
        })
        .collect();
    world.round();
    let held = |world: &World, by| {
        let holds = |id: &&EntityId| world.holder(**id) == Some(by);
        walkers.iter().filter(holds).count()
    };
    assert!(held(&world, A) >= 2 && held(&world, B) >= 2, "spread");
    // B's game never speaks. A's has all of them soon, and from then on B holds one at most.
    let mut most = 0;
    for step in 0..240u32 {
        world.now += EVERY;
        for id in &walkers {
            if world.holder(*id) == Some(A) {
                world.says(A, *id, 10.0);
            }
        }
        world.round();
        if step > 20 {
            most = most.max(held(&world, B));
        }
    }
    assert_eq!(most, 1, "one now and then, to see whether it speaks");
    // It speaks: it has its share again.
    for _ in 0..200u32 {
        world.now += EVERY;
        for id in &walkers {
            if let Some(player) = world.holder(*id) {
                world.says(player, *id, 10.0);
            }
        }
        world.round();
    }
    assert!(held(&world, B) >= 2, "{}", held(&world, B));
}

/// A game's syncs, twenty and forty a second.
const SYNCS: [Duration; 2] = [Duration::from_millis(50), Duration::from_millis(25)];
/// A game says how a still entity is this often.
const SAID_EVERY: Duration = Duration::from_millis(500);

/// Every kind at every pace.
fn every_kind_and_pace() -> impl Iterator<Item = (Kind, Duration)> {
    every_kind()
        .into_iter()
        .flat_map(|kind| SYNCS.map(|sync| (kind, sync)))
}

#[test]
fn a_server_that_takes_a_part_of_the_syncs_takes_no_game_for_silent() {
    for (kind, sync) in every_kind_and_pace() {
        let said_every = (SAID_EVERY.as_millis() / sync.as_millis()) as u32;
        let mut world = World::new(&[there(A, 5.0), there(B, 20.0)]);
        let id = world.make(kind);
        world.round();
        assert_eq!(world.holder(id), Some(A), "{kind:?}");
        // One in six gets through, in no order: more than three seconds pass without a word.
        let (mut chance, mut last, mut longest) = (7u32, world.now, Duration::ZERO);
        for sent in 0..12_000u32 {
            world.now += sync;
            chance = chance.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if (chance >> 16).is_multiple_of(6) {
                world.registry.synced(A, sent + 1, world.now);
                if sent.is_multiple_of(said_every) {
                    longest = longest.max(world.now - last);
                    last = world.now;
                    assert!(world.says(A, id, 0.0), "{kind:?} after {sent}");
                }
            }
            world.round();
            assert_eq!(world.holder(id), Some(A), "{kind:?} after {sent}");
        }
        assert!(longest > UNREPORTED * 2, "{longest:?}");
    }
}

#[test]
fn a_game_whose_syncs_leave_one_out_loses_it_and_so_does_one_that_ends() {
    for (kind, sync) in every_kind_and_pace() {
        for ends in [false, true] {
            let mut world = World::new(&[there(A, 5.0), there(B, 20.0)]);
            let id = world.make(kind);
            world.round();
            world.registry.synced(A, 1, world.now);
            assert!(world.says(A, id, 0.0), "{kind:?}");
            let (mut syncs, most) = (
                0,
                ((ENOUGH + EVERY / 4).as_millis() / sync.as_millis()) as u32,
            );
            while world.holder(id) == Some(A) {
                world.now += sync;
                syncs += 1;
                assert!(syncs <= most, "{kind:?}, ends: {ends}");
                if !ends {
                    world.registry.synced(A, 1 + syncs, world.now);
                }
                world.round();
            }
            assert_eq!(world.holder(id), Some(B), "{kind:?}, ends: {ends}");
        }
    }
}
