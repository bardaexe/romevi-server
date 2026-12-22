// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::entity::{
    Body, Detail, ENTITY_BASE, EntityId, Kind, ObjectDetail, PackedBody, Report, Role, object_flag,
    ped,
};
use romevi_session::{DRIVER, PlayerId};

use super::*;

fn car(registry: &mut Registry, x: f32) -> EntityId {
    registry
        .create(
            Kind::Vehicle,
            0xC0FFEE,
            &Body::at([x, 0.0, 0.0], 0.0),
            Origin::Resource("garage".into()),
        )
        .unwrap()
}

fn here(id: u64, x: f32) -> Presence {
    Presence {
        id: PlayerId::new(id),
        position: Some([x, 0.0, 0.0]),
        active: true,
    }
}

fn report(id: EntityId, generation: u32, x: f32) -> Report {
    Report {
        id,
        generation,
        body: PackedBody::pack(&Body::at([x, 0.0, 0.0], 0.0)).unwrap(),
    }
}

#[test]
fn ids_are_the_server_s_never_reused_and_limits_hold() {
    let mut registry = Registry::default();
    let first = car(&mut registry, 0.0);
    assert_eq!(first.get(), ENTITY_BASE);
    registry.remove(first).unwrap();
    let second = car(&mut registry, 0.0);
    assert_eq!(second.get(), ENTITY_BASE + 1);
    // No model, or a state that is not one, is refused.
    assert_eq!(
        registry.create(
            Kind::Vehicle,
            0,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("x".into())
        ),
        Err(Refusal::State)
    );
    assert_eq!(
        registry.create(
            Kind::Vehicle,
            1,
            &Body::at([f32::NAN, 0.0, 0.0], 0.0),
            Origin::Resource("x".into())
        ),
        Err(Refusal::State)
    );
    // A player brings in at most MAX_PROPOSED.
    let player = PlayerId::new(3);
    for _ in 0..MAX_PROPOSED {
        registry
            .create(
                Kind::Vehicle,
                1,
                &Body::at([0.0; 3], 0.0),
                Origin::Player(player),
            )
            .unwrap();
    }
    assert_eq!(
        registry.create(
            Kind::Vehicle,
            1,
            &Body::at([0.0; 3], 0.0),
            Origin::Player(player)
        ),
        Err(Refusal::Limit)
    );
}

#[test]
fn the_driver_simulates_and_reports_of_other_generations_are_dropped() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry, 0.0);
    let (a, b) = (PlayerId::new(1), PlayerId::new(2));
    let sat = registry
        .sit(a, id, DRIVER, Some([2.0, 0.0, 0.0]), false, now)
        .unwrap();
    assert_eq!(sat.from, None);
    assert_eq!(
        sat.happenings,
        [Happening::Simulator {
            entity: id,
            from: None,
            to: Some(a),
            generation: 2
        }]
    );
    // The simulator's reports count, newer ones only; nobody else's do.
    assert!(registry.report(a, 10, &report(id, 2, 5.0)));
    assert!(!registry.report(a, 9, &report(id, 2, 6.0)));
    assert!(!registry.report(b, 11, &report(id, 2, 7.0)));
    assert!(!registry.report(a, 11, &report(id, 1, 7.0)));
    assert_eq!(registry.get(id).unwrap().position()[0], 5.0);
    // A second claimant of the driver's seat is told no; a passenger seat is free.
    assert_eq!(
        registry
            .sit(b, id, DRIVER, Some([5.0, 1.0, 0.0]), false, now)
            .err(),
        Some(Refusal::Taken)
    );
    registry
        .sit(b, id, 0, Some([5.0, 1.0, 0.0]), false, now)
        .unwrap();
    // The driver leaves; the passenger moves over: their game takes it.
    assert_eq!(registry.leave(a), Some((id, DRIVER)));
    let moved = registry.sit(b, id, DRIVER, None, false, now).unwrap();
    assert_eq!(moved.from, Some((id, 0)));
    assert!(matches!(
        moved.happenings[..],
        [Happening::Simulator {
            from: Some(_),
            to: Some(_),
            generation: 3,
            ..
        }]
    ));
    // A's late report, of the old generation, is dropped.
    assert!(!registry.report(a, 12, &report(id, 2, 50.0)));
    assert!(registry.report(b, 1, &report(id, 3, 6.0)));
}

#[test]
fn a_wreck_is_its_simulating_game_s_word_and_stays_one() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry, 0.0);
    let a = PlayerId::new(1);
    registry.sit(a, id, DRIVER, None, true, now).unwrap();
    let generation = registry.get(id).unwrap().generation;
    assert!(!registry.destroyed(id));
    // Its game says it exploded: a wreck, with no new generation to take up.
    assert_eq!(registry.wreck_reported(id), Ok(true));
    assert_eq!(registry.wreck_reported(id), Ok(false), "once");
    let entity = registry.get(id).unwrap();
    assert!(registry.destroyed(id));
    assert_eq!((entity.body.engine, entity.body.body), (-4000, 0));
    assert_eq!(entity.generation, generation);
    // A report sent before its game knew still leaves it a wreck.
    assert!(registry.report(a, 1, &report(id, generation, 3.0)));
    assert!(registry.destroyed(id));
    assert_eq!(registry.get(id).unwrap().position()[0], 3.0);
    assert_eq!(
        registry.wreck_reported(EntityId::new(u64::from(ENTITY_BASE) + 99).unwrap()),
        Err(Refusal::Unknown)
    );
}

#[test]
fn seats_are_refused_far_away_locked_or_out_of_range_unless_forced() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry, 0.0);
    let (a, b) = (PlayerId::new(1), PlayerId::new(2));
    assert_eq!(
        registry
            .sit(a, id, 0, Some([30.0, 0.0, 0.0]), false, now)
            .err(),
        Some(Refusal::TooFar)
    );
    assert_eq!(
        registry.sit(a, id, 16, Some([0.0; 3]), false, now).err(),
        Some(Refusal::Seat)
    );
    let unknown = EntityId::new(u64::from(ENTITY_BASE) + 99).unwrap();
    assert_eq!(
        registry
            .sit(a, unknown, 0, Some([0.0; 3]), false, now)
            .err(),
        Some(Refusal::Unknown)
    );
    registry.set_locked(id, true).unwrap();
    assert_eq!(
        registry.sit(a, id, 0, Some([0.0; 3]), false, now).err(),
        Some(Refusal::Locked)
    );
    // A resource's order goes through, and puts whoever had the seat out.
    registry.sit(a, id, DRIVER, None, true, now).unwrap();
    let sat = registry.sit(b, id, DRIVER, None, true, now).unwrap();
    assert!(sat.happenings.contains(&Happening::Left {
        player: a,
        entity: id,
        seat: DRIVER
    }));
    assert_eq!(registry.seat_of(a), None);
    assert_eq!(registry.seat_of(b), Some((id, DRIVER)));
    // Inside a locked vehicle, changing seats is allowed.
    registry.sit(b, id, 1, None, false, now).unwrap();
}

#[test]
fn a_seat_is_given_up_when_the_game_shows_its_player_out_after_the_grace() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry, 0.0);
    let a = PlayerId::new(1);
    registry.sit(a, id, 0, Some([0.0; 3]), false, now).unwrap();
    // Still walking to the door: kept.
    assert_eq!(
        registry.observe(a, false, now + Duration::from_secs(2)),
        None
    );
    assert_eq!(registry.observe(a, true, now + SEAT_GRACE), None);
    let out = now + SEAT_GRACE + Duration::from_millis(10);
    assert_eq!(registry.observe(a, false, out), None);
    assert_eq!(registry.observe(a, false, out + UNSEATED), Some((id, 0)));
    assert!(registry.get(id).unwrap().seats.is_empty());
}

#[test]
fn a_left_vehicle_stays_with_its_driver_then_the_nearest_then_rests() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry, 0.0);
    let (a, b) = (PlayerId::new(1), PlayerId::new(2));
    // Nobody near: nobody simulates it.
    assert!(registry.maintain(now, &[here(1, 1000.0)], None).is_empty());
    // Someone comes near: their game takes it.
    let happened = registry.maintain(now, &[here(1, 100.0), here(2, 120.0)], None);
    assert!(matches!(
        happened[..],
        [Happening::Simulator { to: Some(p), .. }] if p == a
    ));
    registry
        .sit(b, id, DRIVER, Some([1.0, 0.0, 0.0]), false, now)
        .unwrap();
    registry.leave(b);
    // B walked away but not far: still B's.
    assert!(
        registry
            .maintain(now, &[here(1, 10.0), here(2, 150.0)], None)
            .is_empty()
    );
    assert_eq!(registry.get(id).unwrap().simulator, Some(b));
    // B is far: the nearest (A) takes it.
    let happened = registry.maintain(now, &[here(1, 10.0), here(2, 250.0)], None);
    assert!(matches!(
        happened[..],
        [Happening::Simulator { from: Some(f), to: Some(t), .. }] if f == b && t == a
    ));
    // A's game goes silent: nobody near any more, it rests.
    let silent = Presence {
        active: false,
        ..here(1, 10.0)
    };
    let happened = registry.maintain(now, &[silent, here(2, 250.0)], None);
    assert!(matches!(
        happened[..],
        [Happening::Simulator { to: None, .. }]
    ));
}

#[test]
fn abandoned_vehicles_leave_the_world_unless_kept() {
    let start = Instant::now();
    let mut registry = Registry::default();
    let (left, kept, owned) = (
        car(&mut registry, 0.0),
        car(&mut registry, 10.0),
        registry
            .create(
                Kind::Vehicle,
                1,
                &Body::at([20.0, 0.0, 0.0], 0.0),
                Origin::Player(PlayerId::new(2)),
            )
            .unwrap(),
    );
    registry.set_orphan(kept, Orphan::Keep).unwrap();
    registry.set_orphan(owned, Orphan::WithOwner).unwrap();
    let abandon = Some(Duration::from_secs(60));
    let far = [here(1, 5000.0), here(2, 5000.0)];
    assert!(registry.maintain(start, &far, abandon).is_empty());
    // Someone passing by resets the clock.
    registry.maintain(
        start + Duration::from_secs(50),
        &[here(1, 100.0), here(2, 5000.0)],
        abandon,
    );
    let happened = registry.maintain(start + Duration::from_secs(70), &far, abandon);
    assert!(
        happened
            .iter()
            .all(|h| !matches!(h, Happening::Removed { .. }))
    );
    // Its owner leaves the server: gone with them.
    let happened = registry.maintain(start + Duration::from_secs(80), &far[..1], abandon);
    assert_eq!(
        happened,
        [Happening::Removed {
            entity: owned,
            reason: Removal::OwnerLeft
        }]
    );
    let happened = registry.maintain(start + Duration::from_secs(131), &far, abandon);
    assert_eq!(
        happened,
        [Happening::Removed {
            entity: left,
            reason: Removal::Abandoned
        }]
    );
    assert!(registry.get(kept).is_some());
    // A player who leaves gives up their seat.
    let a = PlayerId::new(1);
    registry.sit(a, kept, 0, None, true, start).unwrap();
    let happened = registry.maintain(start, &[], abandon);
    assert!(happened.contains(&Happening::Left {
        player: a,
        entity: kept,
        seat: 0
    }));
}

#[test]
fn the_grid_finds_what_is_near_and_follows_moves() {
    let now = Instant::now();
    let mut registry = Registry::default();
    let near = car(&mut registry, 10.0);
    let far = car(&mut registry, 2000.0);
    let found = |registry: &Registry, x: f32| {
        registry
            .near([x, 0.0, 0.0], 300.0)
            .map(|entity| entity.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(found(&registry, 0.0), [near]);
    // Driven across the map, it is found where it is.
    let a = PlayerId::new(1);
    registry.sit(a, far, DRIVER, None, true, now).unwrap();
    assert!(registry.report(a, 1, &report(far, 2, -5.0)));
    let mut ids = found(&registry, 0.0);
    ids.sort();
    assert_eq!(ids, [near, far]);
    assert!(found(&registry, 2000.0).is_empty());
    // A resource's change is a new generation.
    registry
        .change(near, |body| body.position = [3000.0, 0.0, 0.0])
        .unwrap();
    assert_eq!(registry.get(near).unwrap().generation, 2);
    assert_eq!(found(&registry, 3000.0), [near]);
}

#[test]
fn dead_peds_lie_there_for_the_owner_s_time_unless_kept() {
    let start = Instant::now();
    let mut registry = Registry::default();
    let ped = |registry: &mut Registry, x: f32| {
        registry
            .create(
                Kind::Ped,
                0x1234,
                &Body::at([x, 0.0, 0.0], 0.0),
                Origin::Resource("guards".into()),
            )
            .unwrap()
    };
    let (fallen, kept, alive) = (
        ped(&mut registry, 0.0),
        ped(&mut registry, 1.0),
        ped(&mut registry, 2.0),
    );
    registry.set_orphan(kept, Orphan::Keep).unwrap();
    for id in [fallen, kept] {
        registry
            .decide_body(id, |body| body.flags |= ped::DEAD)
            .unwrap();
    }
    let lifetimes = Lifetimes {
        abandon: None,
        dead: Some(Duration::from_secs(60)),
        ..Lifetimes::default()
    };
    let near = [here(1, 0.0)];
    let happened = registry.maintain(start, &near, lifetimes);
    assert!(
        happened
            .iter()
            .all(|h| !matches!(h, Happening::Removed { .. }))
    );
    let happened = registry.maintain(start + Duration::from_secs(59), &near, lifetimes);
    assert!(
        happened
            .iter()
            .all(|h| !matches!(h, Happening::Removed { .. }))
    );
    let happened = registry.maintain(start + Duration::from_secs(60), &near, lifetimes);
    assert_eq!(
        happened
            .iter()
            .filter(|h| matches!(h, Happening::Removed { .. }))
            .collect::<Vec<_>>(),
        [&Happening::Removed {
            entity: fallen,
            reason: Removal::Dead
        }]
    );
    assert!(registry.get(kept).is_some() && registry.get(alive).is_some());
    // Brought back to life, the clock starts again from its next death; 0 keeps the dead.
    registry
        .decide_body(kept, |body| body.flags &= !ped::DEAD)
        .unwrap();
    registry.maintain(start + Duration::from_secs(61), &near, lifetimes);
    registry.set_orphan(kept, Orphan::WhenAbandoned).unwrap();
    registry
        .decide_body(kept, |body| body.flags |= ped::DEAD)
        .unwrap();
    registry.maintain(start + Duration::from_secs(62), &near, lifetimes);
    let happened = registry.maintain(start + Duration::from_secs(100), &near, lifetimes);
    assert!(
        happened
            .iter()
            .all(|h| !matches!(h, Happening::Removed { .. }))
    );
    let forever = Lifetimes {
        dead: None,
        ..lifetimes
    };
    assert!(
        registry
            .maintain(start + Duration::from_secs(1000), &near, forever)
            .iter()
            .all(|h| !matches!(h, Happening::Removed { .. }))
    );
    let happened = registry.maintain(start + Duration::from_secs(1001), &near, lifetimes);
    assert!(happened.contains(&Happening::Removed {
        entity: kept,
        reason: Removal::Dead
    }));
}

#[test]
fn doors_are_named_by_the_hash_their_resource_chose() {
    let mut registry = Registry::default();
    let door = |hash: u32| {
        Detail::Object(ObjectDetail {
            door: hash,
            ..ObjectDetail::new(Role::Door, object_flag::FROZEN)
        })
    };
    let made = |registry: &mut Registry, hash: u32| {
        registry.create_with(
            Kind::Object,
            0x66,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("doors".into()),
            door(hash),
        )
    };
    let gate = made(&mut registry, 0xABCD).unwrap();
    assert_eq!(registry.door(0xABCD), Some(gate));
    assert_eq!(made(&mut registry, 0xABCD), Err(Refusal::Taken));
    assert_eq!(made(&mut registry, 0), Err(Refusal::State));
    registry.take_out(gate, Removal::Deleted);
    assert_eq!(registry.door(0xABCD), None);
    assert!(made(&mut registry, 0xABCD).is_ok());
}

#[test]
fn a_vehicle_s_lights_horn_doors_and_controls_are_relayed_as_its_driver_s_game_shows_them() {
    use romevi_session::entity::{door, status};
    use romevi_session::inputs::{Inputs, PackedInputs};
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry, 0.0);
    let a = PlayerId::new(1);
    registry.sit(a, id, DRIVER, None, true, now).unwrap();
    let generation = registry.get(id).unwrap().generation;
    let shown = status::ENGINE | status::LIGHTS | status::HAZARD | status::HORN;
    let body = Body {
        flags: shown,
        doors: door::KNOWN,
        inputs: Inputs {
            steering: -1.0,
            throttle: 1.0,
            brake: 0.0,
            handbrake: true,
        },
        ..Body::at([1.0, 0.0, 0.0], 0.0)
    };
    let sent = Report {
        id,
        generation,
        body: PackedBody::pack(&body).unwrap(),
    };
    assert!(registry.report(a, 1, &sent));
    let kept = registry.get(id).unwrap().body;
    assert_eq!((kept.flags, kept.doors), (shown, door::KNOWN));
    assert_eq!(kept.inputs, PackedInputs::pack(&body.inputs));
    // Wrecked, it stays a wreck whatever its lights say.
    assert_eq!(registry.wreck_reported(id), Ok(true));
    assert!(registry.report(a, 2, &sent));
    assert!(registry.destroyed(id));
}

#[test]
fn a_vehicle_s_damage_is_kept_as_its_simulating_game_reports_it_and_a_ped_has_none() {
    use romevi_session::vehicle_damage::{door, tyre, window};
    let now = Instant::now();
    let mut registry = Registry::default();
    let id = car(&mut registry, 0.0);
    let a = PlayerId::new(1);
    registry.sit(a, id, DRIVER, None, true, now).unwrap();
    let generation = registry.get(id).unwrap().generation;
    let damaged = |damage: u32, body: f32| Report {
        id,
        generation,
        body: PackedBody::pack(&Body {
            damage,
            body,
            ..Body::at([1.0, 0.0, 0.0], 0.0)
        })
        .unwrap(),
    };
    let broken = window(1) | door(4) | tyre(0);
    assert!(registry.report(a, 1, &damaged(broken, 640.0)));
    assert_eq!(registry.get(id).unwrap().body.damage, broken);
    // Repaired in its game: whole again.
    assert!(registry.report(a, 2, &damaged(0, 1000.0)));
    assert_eq!(registry.get(id).unwrap().body.damage, 0);
    // A ped's report carries no damage of a vehicle's.
    let ped = registry
        .create(
            Kind::Ped,
            0x1234,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("guards".into()),
        )
        .unwrap();
    registry.hand(ped, Some(a));
    let sent = Report {
        id: ped,
        generation: registry.get(ped).unwrap().generation,
        body: PackedBody::pack(&Body {
            damage: broken,
            ..Body::at([0.0; 3], 0.0)
        })
        .unwrap(),
    };
    assert!(registry.report(a, 3, &sent));
    assert_eq!(registry.get(ped).unwrap().body.damage, 0);
}

#[test]
fn a_ped_s_armour_its_game_reports_is_taken_only_lower_and_a_death_takes_it() {
    let mut registry = Registry::default();
    let body = Body {
        engine: 200.0,
        body: 50.0,
        ..Body::at([0.0; 3], 0.0)
    };
    let id = registry
        .create(Kind::Ped, 0x1234, &body, Origin::Resource("guards".into()))
        .unwrap();
    let a = PlayerId::new(1);
    registry.hand(id, Some(a));
    let generation = registry.get(id).unwrap().generation;
    let sent = |engine: f32, armour: f32| Report {
        id,
        generation,
        body: PackedBody::pack(&Body {
            engine,
            body: armour,
            ..body
        })
        .unwrap(),
    };
    // More armour than the server's is not taken; less is.
    assert!(registry.report(a, 1, &sent(180.0, 80.0)));
    assert_eq!(registry.get(id).unwrap().armour(), 50.0);
    assert!(registry.report(a, 2, &sent(180.0, 20.0)));
    assert_eq!(registry.get(id).unwrap().armour(), 20.0);
    // Its game says it died: the armour goes with the life.
    assert!(registry.report(a, 3, &sent(0.0, 20.0)));
    let kept = registry.get(id).unwrap().body;
    assert_eq!((kept.engine, kept.body), (0, 0));
}
