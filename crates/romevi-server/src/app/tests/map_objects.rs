// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The map's broken and looted objects over loopback: one game reports, another near it is
//! ordered the state, and a third that comes near later gets it on arrival.
use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_session::map_object::{MapObject, map_object_state};
use romevi_session::packet::ToServer;
use romevi_session::{Action, Combat, Pushed, Transform};
use serde_json::Value;

use crate::world::objects::map::TELL_RADIUS;
use crate::{Server, ServerOptions};

const CASE: u64 = 0x0123_4567_89AB_CDEF;
/// Out of the reach games are told in, and inside it: one step the server's motion check takes
/// (a jump of hundreds of metres it refuses).
const FAR: f32 = TELL_RADIUS + 10.0;
const NEAR: f32 = TELL_RADIUS - 10.0;

/// A player standing at `x`, alive (as a game reports it once its player is spawned).
fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0)
        .unwrap()
        .with_action(Action::default())
        .unwrap()
        .with_combat(Some(Combat {
            weapon: 0,
            health: 200,
            max_health: 200,
            aim: None,
        }))
        .unwrap()
}

struct Game {
    connection: Connection,
    sequence: u32,
    x: f32,
}

impl Game {
    fn sync(&mut self) {
        self.sequence += 1;
        self.connection
            .synchronize_waiting(
                0,
                self.sequence,
                Some(pose(self.x)),
                &[],
                Duration::from_secs(5),
            )
            .unwrap();
    }
}

/// The objects of the next `mapObjects` order on `stream`, syncing `game` meanwhile (the
/// server tells a game that came near as its syncs come).
fn next_objects(game: &mut Game, stream: &romevi_link::Listener) -> Vec<Value> {
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        game.sync();
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(100))
            && let Some(event) = crate::heard::orders(packets)
                .into_iter()
                .find(|event| event.name == romevi_session::order::MAP_OBJECTS)
        {
            return event.args[0]["objects"].as_array().unwrap().clone();
        }
    }
    panic!("no mapObjects came");
}

#[test]
fn a_broken_case_reaches_the_game_beside_it_and_one_that_comes_near() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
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
    let (mut a, mut b, mut c) = (join("alice", 0.0), join("bob", 10.0), join("carol", FAR));
    for _ in 0..2 {
        for game in [&mut a, &mut b, &mut c] {
            game.sync();
        }
    }
    let (a_stream, b_stream, c_stream) = (
        a.connection.listen().unwrap(),
        b.connection.listen().unwrap(),
        c.connection.listen().unwrap(),
    );
    let broken = MapObject {
        model: CASE,
        position: [2.0, 0.0, 0.0],
        state: map_object_state::BROKEN,
    };
    a.connection.push(&ToServer::MapObject(broken)).unwrap();
    let objects = next_objects(&mut b, &b_stream);
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0]["model"].as_u64(), Some(CASE));
    assert_eq!(objects[0]["state"].as_u64(), Some(1));
    // The reporter is answered with what the server holds.
    let answer = next_objects(&mut a, &a_stream);
    assert_eq!(answer[0]["state"].as_u64(), Some(1));
    // Carol comes near enough: told on arrival.
    c.x = NEAR;
    let objects = next_objects(&mut c, &c_stream);
    assert_eq!(objects[0]["position"][0].as_f64(), Some(2.0));
    assert_eq!(
        server.shared.map_objects(0, [0.0; 3], 50.0),
        [broken],
        "the server holds it"
    );
}
