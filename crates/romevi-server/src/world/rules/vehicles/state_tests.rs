// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's state in its detail (protocol 29), the world's rules alone: the engine lock, the
//! dirt and the plate.
use std::time::{Duration, Instant};

use romevi_session::condition::VehicleCondition;
use romevi_session::entity::{Body, Detail, EntityId, Kind, PackedBody, Report, status, take};
use romevi_session::handling::Handling;
use romevi_session::plate::Plate;
use romevi_session::{Motion, Player, PlayerId, Transform};
use serde_json::json;

use crate::world::World;
use crate::world::entities::{Origin, Refusal};
use crate::world::roster::{Requester, Seat};

use super::state::DIRT_SETTLE;

/// A model no game would make, for the tests' cars.
const MODEL: u64 = 0x0123_4567_89AB_CDEF;
/// The player whose game simulates the tests' car.
const DRIVER_ID: u64 = 1;
/// Another player, near.
const OTHER_ID: u64 = 2;

/// A world of two players at the map's centre, connected and loaded.
pub(super) fn world(now: Instant) -> World<()> {
    let mut world = World::new();
    for id in [DRIVER_ID, OTHER_ID] {
        let id = PlayerId::new(id);
        world.players.insert(
            id,
            Player {
                id,
                name: format!("player {}", id.get()),
                motion: Some(Motion {
                    sequence: 1,
                    transform: Some(Transform::new([0.0; 3], 0.0).unwrap()),
                }),
            },
        );
        let mut seat = Seat::new((), connection(id), now);
        seat.loaded = Some(world.world_epoch);
        world.seats.insert(id, seat);
    }
    world
}

pub(super) fn connection(id: PlayerId) -> u64 {
    id.get() + 100
}

/// A resource's car, simulated by [`DRIVER_ID`]'s game.
pub(super) fn car(world: &mut World<()>) -> EntityId {
    let car = world
        .entities
        .create(
            Kind::Vehicle,
            MODEL,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("test".into()),
        )
        .unwrap();
    world.entities.hand(car, Some(PlayerId::new(DRIVER_ID)));
    car
}

/// The simulating game's report of `car` with `flags`, in its sync numbered `sequence`.
fn report(world: &mut World<()>, car: EntityId, flags: u16, sequence: u32) -> bool {
    let generation = world.entities.get(car).unwrap().generation;
    let body = PackedBody::pack(&Body {
        flags,
        ..Body::at([1.0, 0.0, 0.0], 0.0)
    })
    .unwrap();
    world.entities.report(
        PlayerId::new(DRIVER_ID),
        sequence,
        &Report {
            id: car,
            generation,
            body,
        },
    )
}

/// `id`'s game, on its own connection.
pub(super) fn member(id: u64) -> Requester {
    let id = PlayerId::new(id);
    Requester {
        id,
        connection: connection(id),
    }
}

fn flags(world: &World<()>, car: EntityId) -> u16 {
    world.entities.get(car).unwrap().body.flags
}

#[test]
fn a_vehicle_with_nothing_decided_has_no_detail() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    assert_eq!(world.entities.get(car).unwrap().detail, Detail::None);
    world.lock_engine(car, true).unwrap();
    assert_ne!(world.entities.get(car).unwrap().detail, Detail::None);
    world.lock_engine(car, false).unwrap();
    assert_eq!(world.entities.get(car).unwrap().detail, Detail::None);
}

#[test]
fn a_locked_engine_is_off_in_what_the_server_holds_until_unlocked() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    assert!(report(&mut world, car, status::ENGINE | status::LIGHTS, 1));
    assert_ne!(flags(&world, car) & status::ENGINE, 0);
    // Locking turns it off in what the server holds, with no new generation: the simulator
    // stops it on its own copy, from its views.
    let generation = world.entities.get(car).unwrap().generation;
    world.lock_engine(car, true).unwrap();
    assert_eq!(
        world.vehicle_state(car).map(|v| v.engine_locked),
        Some(true)
    );
    assert_eq!(flags(&world, car) & status::ENGINE, 0);
    assert_eq!(world.entities.get(car).unwrap().generation, generation);
    assert!(
        world
            .entities
            .get(car)
            .unwrap()
            .packed()
            .detail
            .vehicle_detail()
            .engine_locked
    );
    // A report that has it running is stored without it; the rest of its flags stay.
    assert!(report(&mut world, car, status::ENGINE | status::LIGHTS, 2));
    assert_eq!(flags(&world, car), status::LIGHTS);
    // A resource cannot start it.
    assert_eq!(world.set_engine_on(car, true), Err(Refusal::EngineLocked));
    assert_eq!(world.set_engine_on(car, false), Ok(()));
    // Unlocked, a report's running engine is taken again, and a resource may start it.
    world.lock_engine(car, false).unwrap();
    assert!(report(&mut world, car, status::ENGINE, 3));
    assert_ne!(flags(&world, car) & status::ENGINE, 0);
    assert_eq!(world.set_engine_on(car, true), Ok(()));
    // Locking an engine that is off changes nothing the simulator must take up.
    world.set_engine_on(car, false).unwrap();
    let generation = world.entities.get(car).unwrap().generation;
    world.lock_engine(car, true).unwrap();
    assert_eq!(world.entities.get(car).unwrap().generation, generation);
}

#[test]
fn only_a_vehicle_s_engine_is_locked() {
    let now = Instant::now();
    let mut world = world(now);
    let gone = EntityId::new(u64::from(romevi_session::entity::ENTITY_BASE) + 99).unwrap();
    assert_eq!(world.lock_engine(gone, true), Err(Refusal::Unknown));
    assert_eq!(world.set_engine_on(gone, true), Err(Refusal::Unknown));
    let ped = world
        .entities
        .create(
            Kind::Ped,
            MODEL,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("test".into()),
        )
        .unwrap();
    assert_eq!(world.lock_engine(ped, true), Err(Refusal::Unknown));
}

#[test]
fn a_resource_s_dirt_and_the_simulator_s_readings() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    let dirt = |world: &World<()>| world.vehicle_state(car).and_then(|vehicle| vehicle.dirt);
    assert_eq!(dirt(&world), None);
    // The simulator's reading is taken, in steps; another game's, or a level the game does not
    // have, is not.
    world
        .read_dirt(&member(DRIVER_ID), (car.get(), 0.25), now)
        .unwrap();
    assert_eq!(dirt(&world), Some(50));
    world
        .read_dirt(&member(OTHER_ID), (car.get(), 0.75), now)
        .unwrap();
    let stranger = Requester {
        id: PlayerId::new(DRIVER_ID),
        connection: 7,
    };
    world.read_dirt(&stranger, (car.get(), 0.75), now).unwrap();
    for bad in [-0.1, 1.5, f32::NAN, f32::INFINITY] {
        world
            .read_dirt(&member(DRIVER_ID), (car.get(), bad), now)
            .unwrap();
    }
    assert_eq!(dirt(&world), Some(50));
    // A resource washes it: a reading within DIRT_SETTLE does not undo it; one after is taken.
    world.set_dirt(car, 0.0, now).unwrap();
    assert_eq!(dirt(&world), Some(0));
    let soon = now + DIRT_SETTLE - Duration::from_millis(1);
    world
        .read_dirt(&member(DRIVER_ID), (car.get(), 0.25), soon)
        .unwrap();
    assert_eq!(dirt(&world), Some(0));
    world
        .read_dirt(&member(DRIVER_ID), (car.get(), 0.3), now + DIRT_SETTLE)
        .unwrap();
    assert_eq!(dirt(&world), Some(60));
    assert!(
        world
            .entities
            .get(car)
            .unwrap()
            .packed()
            .detail
            .vehicle_detail()
            .dirt
            == Some(60)
    );
    // A resource's level that is not one is refused; so is a vehicle that is not there.
    for bad in [-0.1, 1.01, f32::NAN] {
        assert_eq!(world.set_dirt(car, bad, now), Err(Refusal::State));
    }
    let gone = EntityId::new(u64::from(car.get()) + 1).unwrap();
    assert_eq!(world.set_dirt(gone, 0.5, now), Err(Refusal::Unknown));
    world
        .read_dirt(&member(DRIVER_ID), (gone.get(), 0.5), now)
        .unwrap();
}

#[test]
fn a_resource_s_plate_and_the_one_the_simulator_read() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    let plate = |world: &World<()>| world.vehicle_state(car).and_then(|vehicle| vehicle.plate);
    let changed = |decisions: &crate::world::decisions::Decisions| {
        decisions
            .resources
            .iter()
            .map(|(source, event)| (*source, event.name.clone(), event.args.clone()))
            .collect::<Vec<_>>()
    };
    let id = u64::from(car.get());
    // Another game's, a text that is not a plate, and one from the right player on another
    // connection are let go.
    let stranger = Requester {
        id: PlayerId::new(DRIVER_ID),
        connection: 7,
    };
    for (member, text) in [
        (member(OTHER_ID), "12ABC345"),
        (member(DRIVER_ID), "lower"),
        (member(DRIVER_ID), ""),
        (member(DRIVER_ID), "123456789"),
        (stranger, "12ABC345"),
    ] {
        let decisions = world.read_plate(&member, (car.get(), text)).unwrap();
        assert!(decisions.resources.is_empty());
    }
    assert_eq!(plate(&world), None);
    // The simulator's: taken, and the resources hear of it, with no previous.
    let decisions = world
        .read_plate(&member(DRIVER_ID), (car.get(), "12ABC345"))
        .unwrap();
    assert_eq!(plate(&world), Plate::new("12ABC345").ok());
    assert_eq!(
        changed(&decisions),
        [(
            0,
            "romevi:vehiclePlateChanged".to_owned(),
            vec![json!({"vehicle": id, "plate": "12ABC345", "previous": null})]
        )]
    );
    // Known now: the game's word no longer changes it.
    let decisions = world
        .read_plate(&member(DRIVER_ID), (car.get(), "99XYZ999"))
        .unwrap();
    assert!(decisions.resources.is_empty());
    assert_eq!(plate(&world), Plate::new("12ABC345").ok());
    // A resource's: in the next view's detail, the resources hear of it; the same again is no
    // change.
    let decisions = world
        .set_plate(car, Plate::new("ROME VI").unwrap())
        .unwrap();
    assert_eq!(
        changed(&decisions)[0].2,
        vec![json!({"vehicle": id, "plate": "ROME VI", "previous": "12ABC345"})]
    );
    let packed = world.entities.get(car).unwrap().packed();
    assert_eq!(
        packed.detail.vehicle_detail().plate,
        Plate::new("ROME VI").ok()
    );
    let decisions = world
        .set_plate(car, Plate::new("ROME VI").unwrap())
        .unwrap();
    assert!(decisions.resources.is_empty());
    // A vehicle that is not there.
    let gone = EntityId::new(u64::from(car.get()) + 1).unwrap();
    assert_eq!(
        world.set_plate(gone, Plate::new("A").unwrap()).err(),
        Some(Refusal::Unknown)
    );
}

/// The owner's rule: a server change to a simulated vehicle never makes its simulating game take
/// the whole body up, so a moving car is not set back.
#[test]
fn a_moving_simulated_car_keeps_its_motion_through_every_change() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    // Driven: at 40 m along x, at 25 m/s, its engine running.
    let moving = Body {
        flags: status::ENGINE,
        velocity: [25.0, 0.0, 0.0],
        ..Body::at([40.0, 0.0, 0.0], 0.0)
    };
    let generation = world.entities.get(car).unwrap().generation;
    let packed = PackedBody::pack(&moving).unwrap();
    assert!(world.entities.report(
        PlayerId::new(DRIVER_ID),
        1,
        &Report {
            id: car,
            generation,
            body: packed,
        },
    ));
    let motion = |world: &World<()>| {
        let body = world.entities.get(car).unwrap().body.unpack().unwrap();
        (body.position, body.velocity)
    };
    let before = motion(&world);
    world
        .set_plate(car, Plate::new("ROME VI").unwrap())
        .unwrap();
    world.set_dirt(car, 0.0, now).unwrap();
    world
        .read_dirt(&member(DRIVER_ID), (car.get(), 0.5), now + DIRT_SETTLE)
        .unwrap();
    world.lock_engine(car, true).unwrap();
    world.lock_engine(car, false).unwrap();
    // The same generation (nothing to take up), and the server's body still moves as reported.
    let entity = world.entities.get(car).unwrap();
    assert_eq!(entity.generation, generation);
    assert_eq!(motion(&world), before);
    assert_eq!(entity.body.flags & status::ENGINE, 0);
    let detail = entity.packed().detail.vehicle_detail();
    assert_eq!(
        (detail.plate, detail.dirt, detail.engine_locked),
        (Plate::new("ROME VI").ok(), Some(100), false)
    );
}

/// `DRIVER_ID`'s game says `car` caught fire: what the world decided.
fn car_fire(
    world: &mut World<()>,
    car: EntityId,
    now: Instant,
) -> crate::world::decisions::Decisions {
    use romevi_session::blast::{Burning, Ignition};
    let claim = romevi_session::packet::ToServer::Fire(Ignition {
        at: [0.0; 3],
        on: Burning::Vehicle,
        player: None,
        vehicle: Some(u64::from(car.get())),
        own: false,
        weapon: 0,
    });
    let timing = crate::world::rules::blasts::Timing {
        moment: crate::world::Moment {
            now,
            clock: 0,
            requires_spawn: false,
        },
        window: 0,
        sight: crate::world::sight::Settings::default(),
        claims: Default::default(),
    };
    world
        .blast_claim(&member(DRIVER_ID), &claim, timing)
        .unwrap()
        .unwrap()
}

/// Whether `decisions` refused a claim of `DRIVER_ID`'s game.
fn refused(decisions: &crate::world::decisions::Decisions) -> bool {
    decisions.orders.iter().any(|(to, order)| {
        to.get() == DRIVER_ID && matches!(order, romevi_session::order::Order::BlastRefused(_))
    })
}

#[test]
fn a_fireproof_vehicle_takes_no_fire_its_game_claims_until_let_go() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    world.set_fireproof(car, true).unwrap();
    assert_eq!(world.vehicle_state(car).map(|v| v.fireproof), Some(true));
    assert!(refused(&car_fire(&mut world, car, now)));
    world.set_fireproof(car, false).unwrap();
    assert_eq!(world.entities.get(car).unwrap().detail, Detail::None);
    assert!(!refused(&car_fire(
        &mut world,
        car,
        now + Duration::from_secs(1)
    )));
    // Only a vehicle is made fireproof.
    let prop = world
        .entities
        .create(
            Kind::Object,
            MODEL,
            &Body::at([0.0; 3], 0.0),
            Origin::Resource("test".into()),
        )
        .unwrap();
    assert_eq!(world.set_fireproof(prop, true), Err(Refusal::Unknown));
}

/// The simulating game's report of `car`: 5 m on, moving, damaged and a wreck.
fn worse(world: &mut World<()>, car: EntityId, sequence: u32) {
    let body = PackedBody::pack(&Body {
        velocity: [10.0, 0.0, 0.0],
        engine: 200.0,
        body: 300.0,
        flags: status::DESTROYED | status::ENGINE,
        ..Body::at([5.0, 0.0, 0.0], 45.0)
    })
    .unwrap();
    let generation = world.entities.get(car).unwrap().generation;
    let report = Report {
        id: car,
        generation,
        body,
    };
    let driver = PlayerId::new(DRIVER_ID);
    assert!(world.entities.report(driver, sequence, &report));
}

fn body(world: &World<()>, car: EntityId) -> Body {
    world.entities.get(car).unwrap().body.unpack().unwrap()
}

#[test]
fn a_vehicle_held_in_place_stays_where_the_server_has_it_until_let_go() {
    let mut world = world(Instant::now());
    let car = car(&mut world);
    // Its game has the car (all of it was handed over), a metre on.
    assert!(report(&mut world, car, 0, 1));
    world
        .entities
        .decide_body(car, |body| body.velocity = [20.0, 0.0, 0.0])
        .unwrap();
    let before = world.entities.get(car).unwrap().generation;
    world.set_vehicle_frozen(car, true).unwrap();
    // Its game takes the place up, standing still; once.
    let held = world.entities.get(car).unwrap();
    assert_ne!(held.generation, before);
    assert!(held.take.has(take::POSITION | take::VELOCITY));
    assert!(!held.take.has(take::ENGINE_HEALTH));
    let generation = held.generation;
    world.set_vehicle_frozen(car, true).unwrap();
    assert_eq!(world.entities.get(car).unwrap().generation, generation);
    worse(&mut world, car, 1);
    let now = body(&world, car);
    assert_eq!((now.position, now.velocity), ([1.0, 0.0, 0.0], [0.0; 3]));
    assert_eq!((now.heading(), now.engine), (0.0, 200.0));
    world.set_vehicle_frozen(car, false).unwrap();
    worse(&mut world, car, 2);
    assert_eq!(body(&world, car).position, [5.0, 0.0, 0.0]);
}

#[test]
fn an_invincible_vehicle_takes_no_damage_a_game_says_and_a_resource_s_still() {
    let now = Instant::now();
    let mut world = world(now);
    let car = car(&mut world);
    world.set_vehicle_invincible(car, true).unwrap();
    worse(&mut world, car, 1);
    let whole = body(&world, car);
    assert_eq!((whole.engine, whole.body), (1000.0, 1000.0));
    assert_eq!(whole.flags & status::DESTROYED, 0);
    assert_eq!(whole.position, [5.0, 0.0, 0.0]);
    assert!(refused(&car_fire(&mut world, car, now)));
    let broken = VehicleCondition {
        tyres_burst: 1,
        ..VehicleCondition::default()
    };
    let said = (car.get(), broken);
    world.read_condition(&member(DRIVER_ID), said).unwrap();
    assert!(world.vehicle_state(car).unwrap().condition.whole());
    world.set_condition(car, broken).unwrap();
    assert!(!world.vehicle_state(car).unwrap().condition.whole());
    world.set_vehicle_invincible(car, false).unwrap();
    worse(&mut world, car, 2);
    assert_ne!(body(&world, car).flags & status::DESTROYED, 0);
}

#[test]
fn a_faster_vehicle_may_get_farther_and_a_handling_past_its_limits_is_refused() {
    let mut world = world(Instant::now());
    let car = car(&mut world);
    let driver = PlayerId::new(DRIVER_ID);
    let usual = Handling::default();
    assert_eq!(world.vehicle_state(car).unwrap().handling, usual);
    let faster = Handling {
        power: 50,
        top_speed: 100,
        grip: -20,
    };
    world.set_handling(car, faster).unwrap();
    assert_eq!(world.vehicle_state(car).unwrap().handling, faster);
    // Only for who sits in it.
    assert_eq!(world.faster(driver), 1.0);
    world
        .entities
        .sit(
            driver,
            car,
            romevi_session::DRIVER,
            None,
            true,
            Instant::now(),
        )
        .unwrap();
    assert_eq!(world.faster(driver), 2.0);
    let too_much = Handling {
        top_speed: -100,
        ..usual
    };
    assert_eq!(world.set_handling(car, too_much), Err(Refusal::State));
    world.set_handling(car, usual).unwrap();
    assert_eq!(world.faster(driver), 1.0);
    assert_eq!(world.entities.get(car).unwrap().detail, Detail::None);
}
