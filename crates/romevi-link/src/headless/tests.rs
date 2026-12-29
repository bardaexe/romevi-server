// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The pilot step by step, the time passed in: no network, no clock.

use super::pilot::{SEAT_ASK_REACH, SEAT_RETRY};
use super::route::{TRAVEL_SPEED, distance};
use super::*;
use romevi_session::entity::{Body, Detail, EntityId, Kind, Shared};
use romevi_session::order::{Seat, SeatOrder, Spawn};
use romevi_session::packet::ToServer;
use romevi_session::{DRIVER, Order, Update, action};
use std::time::Duration;

const CAR: u64 = 0x00AB_CDEF;

fn at(step: u32) -> Duration {
    TICK * step
}

fn car(id: EntityId, position: [f32; 3]) -> Update {
    Update {
        time: 0,
        revision: 0,
        world_epoch: 0,
        players: Vec::new(),
        entities: vec![Shared {
            id,
            kind: Kind::Vehicle,
            model: CAR,
            body: Body::at(position, 90.0),
            simulator: None,
            generation: 1,
            take: romevi_session::entity::Take::ALL,
            seats: Vec::new(),
            detail: Detail::None,
            street: false,
            event: false,
        }],
    }
}

fn spawn(x: f64) -> Order {
    Order::Spawn(Spawn {
        x,
        y: 0.0,
        z: 10.0,
        heading: 0.0,
        token: "t1".into(),
    })
}

#[test]
fn a_spawn_is_answered_and_the_plan_starts_there() {
    let mut pilot = Pilot::new(Plan::Walk, [0.0; 3]);
    pilot.tick(at(0), None);
    let answers = pilot.heard(&spawn(500.0), at(1));
    assert!(
        matches!(&answers[..], [ToServer::Spawned(spawned)] if spawned.token == "t1"),
        "{answers:?}"
    );
    assert_eq!(pilot.place().position, [500.0, 0.0, 10.0]);
    assert_eq!(pilot.notes(), ["spawned at (500.0, 0.0, 10.0)"]);
    // The walk starts at the spawn, on the loop through it, at walking pace.
    let mut last = pilot.tick(at(1), None).pose.position();
    assert!(distance(last, [500.0, 0.0, 10.0]) < 1e-3, "{last:?}");
    for step in 2..400 {
        let now = pilot.tick(at(step), None).pose.position();
        let moved = distance(now, last);
        assert!(moved < 0.1, "a walk's step, not a jump: {moved}");
        assert!((distance(now, [510.0, 0.0, 10.0]) - route::WALK_RADIUS).abs() < 1e-2);
        last = now;
    }
}

#[test]
fn a_spawned_bot_faces_the_way_it_was_told() {
    let mut order = spawn(0.0);
    if let Order::Spawn(spawn) = &mut order {
        // 220 degrees, as the server sends it.
        spawn.heading = 220f64.to_radians();
    }
    let mut pilot = Pilot::new(Plan::Stand, [0.0; 3]);
    pilot.heard(&order, at(0));
    let heading = pilot.tick(at(1), None).pose.heading().to_degrees();
    assert!(
        (heading.rem_euclid(360.0) - 220.0).abs() < 0.01,
        "{heading}"
    );
}

#[test]
fn standing_stays_put() {
    let mut pilot = Pilot::new(Plan::Stand, [1.0, 2.0, 3.0]);
    for step in 0..10 {
        let pose = pilot.tick(at(step), None).pose;
        assert_eq!(pose.position(), [1.0, 2.0, 3.0]);
        assert_eq!(pose.action().gait, romevi_session::Gait::Still);
    }
}

#[test]
fn a_path_far_away_is_travelled_to_then_played() {
    let path = Path::parse("0,1000,0,0,0\n10,1000,20,0,0").unwrap();
    let mut pilot = Pilot::new(
        Plan::Path {
            path,
            from_spawn: false,
        },
        [0.0; 3],
    );
    let reach = TRAVEL_SPEED * TICK.as_secs_f32();
    let mut last = [0.0; 3];
    let mut arrived = None;
    for step in 0..2000 {
        let now = pilot.tick(at(step), None).pose.position();
        assert!(
            distance(now, last) <= reach + 1e-3,
            "never faster than travel"
        );
        last = now;
        if now[0] == 1000.0 {
            arrived = Some(step);
            break;
        }
    }
    let arrived = arrived.expect("it reached the path");
    // Then it follows the path at the path's own pace: 2 m/s north.
    let one = pilot.tick(at(arrived + 1), None).pose;
    let two = pilot.tick(at(arrived + 2), None).pose;
    assert!((two.position()[1] - one.position()[1] - 0.1).abs() < 1e-3);
    assert_eq!(two.action().gait, romevi_session::Gait::Walk);
}

#[test]
fn a_path_from_the_spawn_starts_where_the_player_is() {
    let path = Path::parse("0,1000,0,0,0\n10,1000,20,0,0").unwrap();
    let mut pilot = Pilot::new(
        Plan::Path {
            path,
            from_spawn: true,
        },
        [5.0, 5.0, 5.0],
    );
    assert_eq!(pilot.tick(at(0), None).pose.position(), [5.0, 5.0, 5.0]);
    let later = pilot.tick(at(20), None).pose.position();
    assert!((later[1] - 7.0).abs() < 1e-3, "{later:?}");
}

#[test]
fn a_seat_is_asked_near_the_vehicle_and_taken_when_granted() {
    let vehicle = EntityId::new(1 << 20).unwrap();
    let mut pilot = Pilot::new(
        Plan::Seat {
            entity: vehicle,
            seat: 0,
        },
        [0.0; 3],
    );
    // No view lists it: the player waits where it is.
    let turn = pilot.tick(at(0), None);
    assert!(turn.send.is_empty());
    assert_eq!(turn.pose.position(), [0.0; 3]);
    // Listed 30 m away: it goes there, and asks once it is near.
    let view = car(vehicle, [30.0, 0.0, 0.0]);
    let mut asked = None;
    for step in 1..40 {
        let turn = pilot.tick(at(step), Some(&view));
        if !turn.send.is_empty() {
            assert!(distance(turn.pose.position(), [30.0, 0.0, 0.0]) <= SEAT_ASK_REACH);
            assert_eq!(
                turn.send,
                [ToServer::Seat {
                    entity: vehicle.get(),
                    seat: 0
                }]
            );
            asked = Some(step);
            break;
        }
    }
    let asked = asked.expect("a seat was asked for");
    // Not again while the answer is awaited.
    assert!(pilot.tick(at(asked + 1), Some(&view)).send.is_empty());
    // Refused: asked again only after a rest.
    let refused = Order::Seat(Seat {
        entity: vehicle.get(),
        seat: 0,
        granted: false,
        code: 3,
    });
    pilot.heard(&refused, at(asked + 2));
    assert!(pilot.notes()[0].contains("refused (code 3)"));
    let rest = (SEAT_RETRY.as_millis() / TICK.as_millis()) as u32;
    assert!(pilot.tick(at(asked + 3), Some(&view)).send.is_empty());
    assert!(
        !pilot
            .tick(at(asked + 2 + rest), Some(&view))
            .send
            .is_empty()
    );
    // Granted: it rides where the vehicle is, in its seat.
    let granted = Order::Seat(Seat {
        entity: vehicle.get(),
        seat: 0,
        granted: true,
        code: 0,
    });
    pilot.heard(&granted, at(asked + 3 + rest));
    assert_eq!(pilot.seated(), Some((vehicle, 0)));
    let moved = car(vehicle, [40.0, 5.0, 0.0]);
    let pose = pilot.tick(at(asked + 4 + rest), Some(&moved)).pose;
    let ride = pose.ride().expect("a ride");
    assert_eq!((ride.model, ride.seat), (CAR, 0));
    assert_eq!(ride.position, [40.0, 5.0, 0.0]);
    assert_eq!(pose.position(), [40.0, 5.0, 0.0]);
    assert!(pose.action().has(action::IN_VEHICLE));
    // A resource takes it out: on foot, and not asked again at once.
    let out = Order::SeatOrder(SeatOrder {
        entity: vehicle.get(),
        seat: None,
        jump: false,
    });
    pilot.heard(&out, at(asked + 5 + rest));
    assert_eq!(pilot.seated(), None);
    let turn = pilot.tick(at(asked + 6 + rest), Some(&moved));
    assert!(turn.send.is_empty() && turn.pose.ride().is_none());
    // A resource's seat order seats it as a driver too.
    let order = Order::SeatOrder(SeatOrder {
        entity: vehicle.get(),
        seat: Some(DRIVER),
        jump: false,
    });
    pilot.heard(&order, at(asked + 7 + rest));
    assert_eq!(pilot.seated(), Some((vehicle, DRIVER)));
}

#[test]
fn a_look_is_answered_as_made_and_its_model_shown() {
    use romevi_session::order::Become;
    let mut pilot = Pilot::new(Plan::Stand, [0.0; 3]);
    assert_eq!(pilot.tick(at(0), None).pose.model(), 0);
    let look = Become {
        model: 0x1234,
        pieces: vec![1, 2],
        variants: Vec::new(),
        height: 0,
        token: 7,
    };
    let answers = pilot.heard(&Order::Look(look), at(1));
    assert!(matches!(
        answers[..],
        [ToServer::LookMade {
            token: 7,
            made: true,
            ..
        }]
    ));
    assert_eq!(pilot.tick(at(1), None).pose.model(), 0x1234);
}
