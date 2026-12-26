// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Two headless games against a real server on loopback (QUIC) (no resources, so no spawn step):
//! a car brought in, its simulator, seats asked and refused, a hand-over, and the car leaving.

use std::sync::Arc;
use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_session::entity::{Body, EntityId, PackedBody, Report};
use romevi_session::packet::ToServer;
use romevi_session::{DRIVER, Pushed, Transform, Update, radio};
use serde_json::Value;

use crate::world::vehicles::Pending;
use crate::{Server, ServerOptions};

const MODEL: u64 = 0x0123_4567_89AB_CDEF;

fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0).unwrap()
}

/// The next event named `name` on a push stream: its first argument.
fn next(stream: &romevi_link::Listener, name: &str) -> Value {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(100))
            && let Some(event) = crate::heard::orders(packets)
                .into_iter()
                .find(|event| event.name == name)
        {
            return event.args[0].clone();
        }
    }
    panic!("no {name} came");
}

struct Game {
    connection: Connection,
    sequence: u32,
    x: f32,
}

impl Game {
    fn sync(&mut self, reports: &[Report]) -> Update {
        self.sequence += 1;
        self.connection
            .synchronize_waiting(
                0,
                self.sequence,
                Some(pose(self.x)),
                reports,
                std::time::Duration::from_secs(5),
            )
            .unwrap()
    }
}

/// Whether `game`'s views come to carry a detail of vehicle `id` that is `wanted`: the packets a
/// game pushes and its syncs go on different streams, so a few syncs may pass first.
fn seen_until(
    game: &mut Game,
    id: EntityId,
    wanted: impl Fn(&romevi_session::entity::VehicleDetail) -> bool,
) -> bool {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        let view = game.sync(&[]);
        if entity(&view, id).is_some_and(|shared| wanted(&shared.detail.vehicle_detail())) {
            return true;
        }
    }
    false
}

fn entity(update: &Update, id: EntityId) -> Option<&romevi_session::entity::Shared> {
    update.entities.iter().find(|entity| entity.id == id)
}

#[test]
fn two_games_share_a_car_its_seats_and_its_simulation() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let shared = Arc::clone(&server.shared);
    let address = server.local_addr().unwrap();
    let join = |name: &str, x: f32| {
        let mut connection = Connection::join(address, name, "").unwrap();
        connection.report_loaded(0).unwrap();
        Game {
            connection,
            sequence: 0,
            x,
        }
    };
    let (mut a, mut b) = (join("alice", 0.0), join("bob", 8.0));
    a.sync(&[]);
    b.sync(&[]);
    let (a_stream, b_stream) = (
        a.connection.listen().unwrap(),
        b.connection.listen().unwrap(),
    );
    let (a_id, b_id) = (a.connection.player_id, b.connection.player_id);
    let propose = |game: &mut Game, reference: u32, model: u64, x: f32| {
        game.connection
            .push(&ToServer::Propose {
                reference,
                model,
                position: [x, 0.0, 0.0],
                rotation: [0.0, 0.0, 90.0],
                velocity: [0.0; 3],
                engine: 1000.0,
                body: 1000.0,
                flags: 1,
                seat: DRIVER,
            })
            .unwrap();
    };

    // A takes a car from traffic and proposes it: shared, with A at the wheel.
    propose(&mut a, 7, MODEL, 1.0);
    let answer = next(&a_stream, "proposal");
    assert_eq!(
        (answer["reference"].as_u64(), answer["code"].as_u64()),
        (Some(7), Some(0))
    );
    let car = EntityId::new(answer["entity"].as_u64().unwrap()).unwrap();
    let view = a.sync(&[]);
    let mine = entity(&view, car).expect("A's view has the car").clone();
    assert_eq!(mine.simulator, Some(a_id));
    assert_eq!(mine.seats, [(DRIVER, a_id)]);
    assert_eq!(mine.model, MODEL);
    // A's game drives it on: B sees it move.
    let moved = Body {
        position: [3.0, 0.0, 0.0],
        ..mine.body
    };
    let report = Report {
        id: car,
        generation: mine.generation,
        body: PackedBody::pack(&moved).unwrap(),
    };
    a.sync(&[report]);
    let view = b.sync(&[]);
    let seen = entity(&view, car).expect("B's view has the car");
    assert_eq!(seen.body.position, [3.0, 0.0, 0.0]);
    assert_eq!(seen.simulator, Some(a_id));
    // B's own report of it is not taken: B does not simulate it.
    b.sync(&[Report {
        body: PackedBody::pack(&Body {
            position: [50.0, 0.0, 0.0],
            ..moved
        })
        .unwrap(),
        ..report
    }]);
    assert_eq!(entity(&b.sync(&[]), car).unwrap().body.position[0], 3.0);

    // B asks for the wheel: taken. A passenger seat: granted.
    let ask = |game: &mut Game, entity: EntityId, seat: i8| {
        game.connection
            .push(&ToServer::Seat {
                entity: entity.get(),
                seat,
            })
            .unwrap();
    };
    ask(&mut b, car, DRIVER);
    let answer = next(&b_stream, "seat");
    assert_eq!(
        (answer["granted"].as_bool(), answer["code"].as_u64()),
        (Some(false), Some(2))
    );
    ask(&mut b, car, 0);
    let answer = next(&b_stream, "seat");
    assert_eq!(answer["granted"].as_bool(), Some(true));
    // A car far away: too far to get in.
    let far = shared
        .create_vehicle("test", MODEL, &Body::at([200.0, 0.0, 0.0], 0.0))
        .unwrap();
    ask(&mut b, far, 0);
    assert_eq!(next(&b_stream, "seat")["code"].as_u64(), Some(7));
    // A resource refuses (as a `Vehicle.OnEntering` handler that returns false does).
    let connection = shared.lobby.lock().unwrap().seats[&b_id].connection;
    shared.settle(
        Pending::Seat {
            player: b_id,
            connection,
            entity: car,
            seat: 1,
        },
        true,
    );
    assert_eq!(next(&b_stream, "seat")["code"].as_u64(), Some(4));

    // A resource tunes the car's radio to the server's own station: B's game hears it in its
    // view. (Who may tune it from a game is `world::rules::tests`.)
    shared.set_radio(car, radio::SERVER).unwrap();
    assert_eq!(
        entity(&b.sync(&[]), car).unwrap().detail.radio(),
        radio::SERVER
    );

    // A resource makes it an emergency vehicle: B's game has it in its view, its radio kept.
    shared.set_emergency(car, true).unwrap();
    let detail = entity(&b.sync(&[]), car).unwrap().detail.vehicle_detail();
    assert_eq!((detail.emergency, detail.radio), (true, radio::SERVER));

    // A gets out; B moves over to the wheel: B's game simulates it now, a new generation.
    a.connection
        .push(&ToServer::Leave { entity: car.get() })
        .unwrap();
    ask(&mut b, car, DRIVER);
    assert_eq!(next(&b_stream, "seat")["granted"].as_bool(), Some(true));
    let view = b.sync(&[]);
    let theirs = entity(&view, car).unwrap().clone();
    assert_eq!(theirs.simulator, Some(b_id));
    assert_eq!(theirs.seats, [(DRIVER, b_id)]);
    assert_eq!(theirs.generation, mine.generation + 1);
    // A's late report, of the old generation, is dropped; B's counts.
    a.sync(&[Report {
        body: PackedBody::pack(&Body {
            position: [9.0, 0.0, 0.0],
            ..moved
        })
        .unwrap(),
        ..report
    }]);
    b.sync(&[Report {
        id: car,
        generation: theirs.generation,
        body: PackedBody::pack(&Body {
            position: [5.0, 0.0, 0.0],
            ..moved
        })
        .unwrap(),
    }]);
    let view = a.sync(&[]);
    let seen = entity(&view, car).unwrap();
    assert_eq!(seen.body.position[0], 5.0);
    assert_eq!(seen.simulator, Some(b_id));

    // A resource locks its engine: both games have it in their views.
    shared.lock_vehicle_engine(car, true).unwrap();
    for game in [&mut a, &mut b] {
        let view = game.sync(&[]);
        assert!(
            entity(&view, car)
                .unwrap()
                .detail
                .vehicle_detail()
                .engine_locked
        );
    }
    shared.lock_vehicle_engine(car, false).unwrap();
    // B's game, which simulates it now, says its dirt: A's view has it. A resource's wash
    // reaches both.
    b.connection
        .push(&ToServer::Dirt {
            entity: car.get(),
            dirt: 0.5,
        })
        .unwrap();
    assert!(seen_until(&mut a, car, |detail| detail.dirt == Some(100)));
    shared.set_vehicle_dirt(car, 0.0).unwrap();
    for game in [&mut a, &mut b] {
        assert!(seen_until(game, car, |detail| detail.dirt == Some(0)));
    }
    // The simulator's plate reaches A; a resource's then reaches both.
    b.connection
        .push(&ToServer::Plate {
            entity: car.get(),
            plate: "12ABC345".into(),
        })
        .unwrap();
    let plate = |text| romevi_session::plate::Plate::new(text).ok();
    assert!(seen_until(&mut a, car, |detail| detail.plate == plate("12ABC345")));
    shared
        .set_vehicle_plate(car, plate("ROME VI").unwrap())
        .unwrap();
    for game in [&mut a, &mut b] {
        assert!(seen_until(game, car, |detail| detail.plate == plate("ROME VI")));
    }
    // A tyre bursts in B's game, which simulates the car: A's view has it. A resource's repair
    // reaches both, with no new generation for B's game to take up.
    b.connection
        .push(&ToServer::Condition {
            entity: car.get(),
            doors: 0,
            tyres: 0b10,
            windows: 0,
            repairs: 0,
        })
        .unwrap();
    assert!(seen_until(&mut a, car, |detail| {
        detail.condition.tyres_burst == 0b10
    }));
    let generation = |game: &mut Game| entity(&game.sync(&[]), car).unwrap().generation;
    let before = generation(&mut b);
    shared.repair_vehicle(car).unwrap();
    for game in [&mut a, &mut b] {
        assert!(seen_until(game, car, |detail| {
            detail.condition.whole() && detail.condition.repairs == 1
        }));
        assert_eq!(generation(game), before);
    }

    // Proposals that are not one: no model, or not for the wheel.
    propose(&mut a, 8, 0, 0.0);
    assert_eq!(next(&a_stream, "proposal")["code"].as_u64(), Some(10));
    a.connection
        .push(&ToServer::Propose {
            reference: 9,
            model: MODEL,
            position: [0.0; 3],
            rotation: [0.0; 3],
            velocity: [0.0; 3],
            engine: 1000.0,
            body: 1000.0,
            flags: 0,
            seat: 0,
        })
        .unwrap();
    assert_eq!(next(&a_stream, "proposal")["code"].as_u64(), Some(8));

    // A resource deletes the car: both games forget it; B is out of it.
    assert!(shared.delete_entity(car));
    assert!(entity(&a.sync(&[]), car).is_none());
    assert!(entity(&b.sync(&[]), car).is_none());
    assert_eq!(shared.vehicle_of(b_id), None);
    assert!(!shared.delete_entity(car));
}

#[test]
fn a_seated_player_who_leaves_the_server_gives_up_the_car() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let shared = Arc::clone(&server.shared);
    let car = shared
        .create_vehicle("test", MODEL, &Body::at([0.0; 3], 0.0))
        .unwrap();
    let now = Instant::now();
    let presence = |id: u64, active: bool| crate::world::entities::Presence {
        id: romevi_session::PlayerId::new(id),
        position: Some([0.0; 3]),
        active,
    };
    let mut lobby = shared.lobby.lock().unwrap();
    let player = romevi_session::PlayerId::new(1);
    lobby
        .entities
        .sit(player, car, DRIVER, None, true, now)
        .unwrap();
    let happened = lobby.entities.maintain(now, &[presence(1, false)], None);
    assert!(happened.contains(&crate::world::entities::Happening::Left {
        player,
        entity: car,
        seat: DRIVER
    }));
    assert_eq!(lobby.entities.get(car).unwrap().simulator, None);
}

#[test]
fn a_player_on_the_way_into_a_seat_reaches_the_others_with_the_seat() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let shared = Arc::clone(&server.shared);
    let address = server.local_addr().unwrap();
    let join = |name: &str, x: f32| {
        let mut connection = Connection::join(address, name, "").unwrap();
        connection.report_loaded(0).unwrap();
        Game {
            connection,
            sequence: 0,
            x,
        }
    };
    let (mut watcher, mut rider) = (join("alice", 0.0), join("bob", 4.0));
    watcher.sync(&[]);
    rider.sync(&[]);
    let rider_stream = rider.connection.listen().unwrap();
    let rider_id = rider.connection.player_id;
    let car = shared
        .create_vehicle("test", MODEL, &Body::at([2.0, 0.0, 0.0], 0.0))
        .unwrap();
    // The rider's game asks for the seat as the game's own way in starts: granted.
    rider
        .connection
        .push(&ToServer::Seat {
            entity: car.get(),
            seat: 0,
        })
        .unwrap();
    assert_eq!(next(&rider_stream, "seat")["granted"].as_bool(), Some(true));
    // Its syncs say it is on the way in (not in the vehicle yet): the watcher's view has the flag
    // as it was sent, and the seat.
    let boarding = Transform::new([4.0, 0.0, 0.0], 0.0)
        .unwrap()
        .with_action(romevi_session::Action {
            flags: romevi_session::action::BOARDING,
            ..Default::default()
        })
        .unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    let mut seen = None;
    while Instant::now() < until && seen.is_none() {
        rider.sequence += 1;
        rider
            .connection
            .synchronize_waiting(
                0,
                rider.sequence,
                Some(boarding),
                &[],
                Duration::from_secs(5),
            )
            .unwrap();
        let view = watcher.sync(&[]);
        let flags = view
            .players
            .iter()
            .find(|(id, _)| *id == rider_id)
            .and_then(|(_, pose)| pose.as_ref())
            .map(|pose| pose.action().flags);
        if flags == Some(romevi_session::action::BOARDING) {
            seen = entity(&view, car).map(|car| car.seats.clone());
        }
    }
    assert_eq!(seen, Some(vec![(0, rider_id)]));
}
