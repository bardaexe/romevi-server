// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Headless games against a real server on loopback: the streets shared between them.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use romevi_session::entity::{EntityId, Kind};
use romevi_session::packet::Ambient;
use romevi_session::{DRIVER, PlayerId};

use crate::world::entities::{self, CELL, Refusal};
use crate::world::streets::{DEFAULT_CELL_PEDS, DUPLICATE};

fn ped(reference: u32, x: f32, y: f32) -> Ambient {
    Ambient {
        reference,
        kind: Kind::Ped.code(),
        model: 0xBEEF,
        position: [x, y, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 200.0,
        body: 0.0,
        flags: 0,
        seat: None,
        appearance: Default::default(),
    }
}

fn car(reference: u32, x: f32, y: f32) -> Ambient {
    Ambient {
        kind: Kind::Vehicle.code(),
        model: 0xC0FFEE,
        engine: 1000.0,
        body: 1000.0,
        ..ped(reference, x, y)
    }
}

/// Two headless games against a real server on loopback TCP, 100 m apart: their areas overlap.
/// Each is given its own cells, proposes what its population made there, sees the other's
/// once (never twice), and when one leaves, the other takes its cells and what is in them.
/// The first event `name` on `stream`, within 5 s.
fn next(stream: &romevi_link::Listener, name: &str) -> serde_json::Value {
    use romevi_session::Pushed;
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

/// A headless game on loopback TCP, standing at `x` on the x axis.
struct Game {
    connection: romevi_link::Connection,
    sequence: u32,
    x: f32,
}

impl Game {
    fn join(address: std::net::SocketAddr, name: &str, x: f32) -> Self {
        let mut connection = romevi_link::Connection::join(address, name, "").unwrap();
        connection.report_loaded(0).unwrap();
        Self {
            connection,
            sequence: 0,
            x,
        }
    }

    fn sync(&mut self) -> romevi_session::Update {
        self.sequence += 1;
        let pose = romevi_session::Transform::new([self.x, 0.0, 0.0], 0.0).unwrap();
        self.connection
            .synchronize_waiting(
                0,
                self.sequence,
                Some(pose),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap()
    }

    /// Sync until the registry has been looked after since now.
    fn settle(&mut self) -> romevi_session::Update {
        std::thread::sleep(entities::MAINTAIN_EVERY + Duration::from_millis(20));
        self.sync()
    }
}

/// A server on loopback for `capacity` players, serving each connection on its own thread.
fn serve(capacity: usize) -> (crate::Server, std::net::SocketAddr) {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    (server, address)
}

#[test]
fn two_games_whose_areas_overlap_share_one_street() {
    use romevi_session::Pushed;
    use romevi_session::packet::ToServer;
    use serde_json::Value;

    let cells = |event: &Value| -> Vec<(i64, i64)> {
        event["cells"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c[0].as_i64().unwrap(), c[1].as_i64().unwrap()))
            .collect()
    };
    type Pairs = Vec<(u64, u64)>;
    let answer = |event: &Value| -> (Pairs, Pairs) {
        let pairs = |key: &str| {
            event[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p[0].as_u64().unwrap(), p[1].as_u64().unwrap()))
                .collect()
        };
        (pairs("accepted"), pairs("refused"))
    };

    let (_server, address) = serve(4);
    let (mut a, mut b) = (
        Game::join(address, "alice", 10.0),
        Game::join(address, "bob", 110.0),
    );
    let (a_stream, b_stream) = (
        a.connection.listen().unwrap(),
        b.connection.listen().unwrap(),
    );
    let (a_id, b_id) = (a.connection.player_id, b.connection.player_id);
    a.sync();
    b.sync();
    a.settle();
    b.settle();

    // Each game is told its own cells, none of them the other's: A, in the world first, has
    // every cell near it, and keeps them while near (B is not given cell (1, 0), which it
    // stands in).
    let (a_told, b_told) = (next(&a_stream, "streets"), next(&b_stream, "streets"));
    assert_eq!(a_told["on"], true);
    assert_eq!(a_told["size"].as_f64(), Some(f64::from(CELL)));
    assert_eq!(a_told["peds"].as_u64(), Some(u64::from(DEFAULT_CELL_PEDS)));
    let (a_cells, b_cells) = (cells(&a_told), cells(&b_told));
    assert!(a_cells.contains(&(0, 0)) && a_cells.contains(&(1, 0)));
    assert!(b_cells.contains(&(2, 0)));
    assert!(a_cells.iter().all(|cell| !b_cells.contains(cell)));

    // Both games' populations made a pedestrian at x = 40 (cell (0, 0), A's). A's is taken;
    // B's is refused (not B's cell), and B shows A's instead. A's second one there is a double.
    let walker = |reference: u32, x: f32| ped(reference, x, 0.0);
    a.connection
        .push(&ToServer::Street {
            entities: vec![walker(1, 40.0), walker(2, 40.5), walker(3, 60.0)],
        })
        .unwrap();
    let (accepted, refused) = answer(&next(&a_stream, "streetAnswer"));
    assert_eq!(accepted.iter().map(|p| p.0).collect::<Vec<_>>(), [1, 3]);
    assert_eq!(refused, [(2, Refusal::Duplicate as u64)]);
    b.connection
        .push(&ToServer::Street {
            entities: vec![walker(1, 40.0), walker(2, 258.0)],
        })
        .unwrap();
    let (b_accepted, refused) = answer(&next(&b_stream, "streetAnswer"));
    assert_eq!(refused, [(1, Refusal::NotYours as u64)]);
    assert_eq!(b_accepted.iter().map(|p| p.0).collect::<Vec<_>>(), [2]);
    let a_ped = EntityId::new(accepted[0].1).unwrap();
    let b_ped = EntityId::new(b_accepted[0].1).unwrap();

    // Each sees every one near it once, none twice: B all three, A the two in its cells (B's
    // is past what A's view shows of peds).
    for (game, shown) in [(&mut a, 2), (&mut b, 3)] {
        let view = game.sync();
        let peds: Vec<_> = view
            .entities
            .iter()
            .filter(|e| e.kind == Kind::Ped)
            .collect();
        assert_eq!(peds.len(), shown, "{peds:?}");
        for (i, one) in peds.iter().enumerate() {
            for other in &peds[i + 1..] {
                assert!(entities::distance(one.body.position, other.body.position) > DUPLICATE);
            }
        }
        let seen = view.entities.iter().find(|e| e.id == a_ped).unwrap();
        assert_eq!(seen.simulator, Some(a_id));
        assert!(seen.street, "a game knows the streets' own");
        if let Some(seen) = view.entities.iter().find(|e| e.id == b_ped) {
            assert_eq!(seen.simulator, Some(b_id));
        }
    }

    // A leaves the server: B is given A's cells and takes over what is in them.
    drop(a_stream);
    drop(a);
    let mut taken = None;
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        b.settle();
        if let Some(Pushed::Packets(packets)) = b_stream.wait(Duration::from_millis(50))
            && let Some(event) = crate::heard::orders(packets)
                .into_iter()
                .find(|e| e.name == "streets")
        {
            taken = Some(cells(&event.args[0]));
            break;
        }
    }
    let taken = taken.expect("B is told its new cells");
    assert!(
        taken.contains(&(0, 0)) && taken.contains(&(1, 0)),
        "{taken:?}"
    );
    let view = b.settle();
    let seen = view.entities.iter().find(|e| e.id == a_ped).unwrap();
    assert_eq!(seen.simulator, Some(b_id), "B simulates A's pedestrian now");
    // B may populate A's old cell now; the pedestrian there is still the only one.
    b.connection
        .push(&ToServer::Street {
            entities: vec![walker(4, 40.3)],
        })
        .unwrap();
    let (_, refused) = answer(&next(&b_stream, "streetAnswer"));
    assert_eq!(refused, [(4, Refusal::Duplicate as u64)]);
}

/// Three headless games standing together on loopback TCP. The first in the world populates
/// their cells and proposes the crowd's pedestrians; the server spreads their simulation over
/// the three games, each game's view says which game simulates each, and every game sees each
/// pedestrian once.
#[test]
fn a_crowd_of_games_shares_the_simulation_of_its_street() {
    use romevi_session::packet::ToServer;

    let (_server, address) = serve(4);
    let mut a = Game::join(address, "alice", 10.0);
    let a_stream = a.connection.listen().unwrap();
    a.sync();
    a.settle();
    let told = next(&a_stream, "streets");
    assert!(
        told["cells"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c[0] == 0 && c[1] == 0)
    );
    // B and C join while A keeps syncing: a game silent for two seconds is out of the world, and
    // its cells go to another, so slow joins must not leave A silent.
    let (mut b, mut c) = std::thread::scope(|scope| {
        let bob = scope.spawn(|| Game::join(address, "bob", 12.0));
        let carol = scope.spawn(|| Game::join(address, "carol", 14.0));
        while !(bob.is_finished() && carol.is_finished()) {
            a.sync();
            std::thread::sleep(Duration::from_millis(200));
        }
        (bob.join().unwrap(), carol.join().unwrap())
    });
    b.sync();
    c.sync();
    let ids = [
        a.connection.player_id,
        b.connection.player_id,
        c.connection.player_id,
    ];
    // A stays in the world while the others join (a slow join must not leave it idle long enough
    // to lose its cells), and the registry looks after the three before A proposes.
    a.settle();
    // A's population made nine pedestrians around the crowd, in cell (0, 0).
    a.connection
        .push(&ToServer::Street {
            entities: (0..9)
                .map(|i| ped(i, 20.0 + 10.0 * i as f32, 30.0))
                .collect(),
        })
        .unwrap();
    let answer = next(&a_stream, "streetAnswer");
    assert_eq!(answer["accepted"].as_array().unwrap().len(), 9, "{answer}");
    // A few rounds: the three games share them.
    for _ in 0..6 {
        a.settle();
        b.sync();
        c.sync();
    }
    for game in [&mut a, &mut b, &mut c] {
        let view = game.sync();
        let peds: Vec<_> = view
            .entities
            .iter()
            .filter(|e| e.kind == Kind::Ped)
            .collect();
        assert_eq!(peds.len(), 9, "each game sees every one, once");
        let mut by: BTreeMap<PlayerId, usize> = BTreeMap::new();
        for ped in &peds {
            assert!(ped.street);
            *by.entry(ped.simulator.expect("simulated")).or_default() += 1;
        }
        assert_eq!(by.len(), 3, "spread over the three games: {by:?}");
        for id in ids {
            let n = by.get(&id).copied().unwrap_or(0);
            assert!((1..entities::SPREAD_MARGIN + 3).contains(&n), "{by:?}");
        }
    }
}

/// A model a resource keeps out of the streets is refused (`Refusal::Resource`), and a car goes
/// with its driver either way; a model let back in is taken.
#[test]
fn a_model_kept_out_of_the_streets_is_refused_with_its_car() {
    use romevi_session::packet::ToServer;

    let (server, address) = serve(4);
    let mut a = Game::join(address, "alice", 10.0);
    let stream = a.connection.listen().unwrap();
    a.sync();
    a.settle();
    next(&stream, "streets");
    server
        .shared
        .set_street_model_allowed("tidy", Some(0xBEEF), false);
    let driver = Ambient {
        seat: Some((1, DRIVER)),
        ..ped(2, 30.0, 30.0)
    };
    let walker = Ambient {
        model: 0xFEED,
        ..ped(3, 60.0, 30.0)
    };
    a.connection
        .push(&ToServer::Street {
            entities: vec![car(1, 30.0, 30.0), driver, walker],
        })
        .unwrap();
    let answer = next(&stream, "streetAnswer");
    let refused: Vec<(u64, u64)> = answer["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_u64().unwrap(), p[1].as_u64().unwrap()))
        .collect();
    let code = Refusal::Resource as u64;
    assert_eq!(refused, [(1, code), (2, code)], "{answer}");
    assert_eq!(answer["accepted"].as_array().unwrap().len(), 1, "{answer}");
    // Let back in: taken.
    server
        .shared
        .set_street_model_allowed("tidy", Some(0xBEEF), true);
    a.connection
        .push(&ToServer::Street {
            entities: vec![
                car(4, 90.0, 30.0),
                Ambient {
                    seat: Some((4, DRIVER)),
                    ..ped(5, 90.0, 30.0)
                },
            ],
        })
        .unwrap();
    let answer = next(&stream, "streetAnswer");
    assert_eq!(answer["accepted"].as_array().unwrap().len(), 2, "{answer}");
}
