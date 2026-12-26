// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The `bot` command's headless players against a real server on the in-memory network: they
//! join, walk their loop, replay a path and sit in a vehicle, stepped with the time passed in.
//! And who a development server lets in.

use std::net::SocketAddr;

use romevi_link::Connection;
use romevi_link::headless::{Bot, Circle, Path, Pilot, Plan, TICK};
use romevi_quic::{MemoryNetwork, Trust};
use romevi_session::entity::Body;
use romevi_session::{Error, PlayerId, Transform};

use crate::{Server, ServerOptions};

const MODEL: u64 = 0x0123_4567_89AB_CDEF;
/// How far the server's stored place may be from the bot's (the wire packs places).
const PACKED: f32 = 0.05;
/// The most steps a test waits for something the server pushes.
const PUSH_STEPS: u32 = 400;

/// A server without accounts on the in-memory network, and its address there.
fn serve(network: &MemoryNetwork) -> (Server, SocketAddr) {
    let address: SocketAddr = "10.1.0.1:46060".parse().unwrap();
    let server = Server::bind_on(
        ServerOptions {
            listen: address,
            capacity: 8,
            key: String::new(),
        },
        network.link(address),
    );
    server.serve_in_background();
    (server, address)
}

/// A bot of `plan`, put at `start`, joined from its own port.
fn join(network: &MemoryNetwork, server: &Server, port: u16, plan: Plan, start: [f32; 3]) -> Bot {
    let endpoint = romevi_quic::Endpoint::client_on(
        network.link(([10, 1, 0, 2], port).into()),
        romevi_quic::Config::game(),
    )
    .unwrap();
    let address = server.local_addr().unwrap();
    let quic = endpoint
        .connect(address, Trust::Key(server.server_key()))
        .unwrap();
    let connection = Connection::join_over(quic, &format!("bot{port}"), "").unwrap();
    Bot::enter(connection, Pilot::new(plan, start)).unwrap()
}

/// Where the server has player `id`.
fn stored(server: &Server, id: PlayerId) -> Option<Transform> {
    server.shared.world(|world| world.pose(id))
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    romevi_link::headless::route::distance(a, b)
}

#[test]
fn a_bot_joins_walks_its_loop_and_is_seen() {
    let network = MemoryNetwork::new(1);
    let (server, _) = serve(&network);
    let start = [100.0, 50.0, 20.0];
    let mut walker = join(&network, &server, 50000, Plan::Walk, start);
    let mut watcher = join(&network, &server, 50001, Plan::Stand, [105.0, 50.0, 20.0]);
    let mut last = TICK;
    for step in 0..60 {
        last = TICK * step;
        walker.step(last).unwrap();
        watcher.step(last).unwrap();
    }
    let walked = stored(&server, walker.player_id()).expect("the server has the walker");
    let wanted = Circle::through(start).at(last).position;
    assert!(distance(walked.position(), wanted) < PACKED, "{walked:?}");
    assert!(distance(walked.position(), start) > 1.0, "it walked");
    assert_eq!(walked.action().gait, romevi_session::Gait::Walk);
    // The other bot's view shows it there.
    let view = watcher.view().expect("a view");
    let (_, seen) = view
        .players
        .iter()
        .find(|(id, _)| *id == walker.player_id())
        .expect("the walker is in the watcher's view");
    assert!(distance(seen.unwrap().position(), wanted) < PACKED);
}

#[test]
fn only_a_bot_that_says_so_may_have_its_voice_recorded() {
    let network = MemoryNetwork::new(12);
    let (server, _) = serve(&network);
    server.shared.set_voice_radius(20.0).unwrap();
    let mut asked = join(&network, &server, 50000, Plan::Stand, [0.0; 3]);
    let other = join(&network, &server, 50001, Plan::Stand, [1.0, 0.0, 0.0]);
    let may_record = |id: PlayerId| {
        let connection = server.shared.world(|world| world.seats[&id].connection);
        server
            .shared
            .voice_talk(|talk| talk.may_record(id.get(), connection))
    };
    assert_eq!(may_record(asked.player_id()), Some(false), "not by itself");
    asked.allow_voice_recording().unwrap();
    assert_eq!(may_record(asked.player_id()), Some(true));
    assert_eq!(may_record(other.player_id()), Some(false));
}

#[test]
fn a_bot_replays_a_recorded_path() {
    let network = MemoryNetwork::new(2);
    let (server, _) = serve(&network);
    // Two metres a second north, then two east.
    let path = Path::parse("seconds,x,y,z,heading\n0,0,0,5,0\n2,0,4,5,0\n4,4,4,5,270").unwrap();
    let plan = Plan::Path {
        path,
        from_spawn: false,
    };
    let mut bot = join(&network, &server, 50000, plan, [0.0, 0.0, 5.0]);
    let id = bot.player_id();
    for step in 0..=20 {
        bot.step(TICK * step).unwrap();
    }
    let one_second = stored(&server, id).unwrap();
    assert!(distance(one_second.position(), [0.0, 2.0, 5.0]) < PACKED);
    for step in 21..=60 {
        bot.step(TICK * step).unwrap();
    }
    let three_seconds = stored(&server, id).unwrap();
    assert!(
        distance(three_seconds.position(), [2.0, 4.0, 5.0]) < PACKED,
        "{three_seconds:?}"
    );
}

#[test]
fn a_bot_goes_to_a_vehicle_and_sits_in_it() {
    let network = MemoryNetwork::new(3);
    let (server, _) = serve(&network);
    let car = server
        .shared
        .create_vehicle("test", MODEL, &Body::at([30.0, 0.0, 0.0], 90.0))
        .unwrap();
    let plan = Plan::Seat {
        entity: car,
        seat: 0,
    };
    let mut bot = join(&network, &server, 50000, plan, [0.0; 3]);
    let mut step = 0;
    while bot.pilot().seated().is_none() {
        assert!(step < PUSH_STEPS, "the bot was never seated");
        bot.step(TICK * step).unwrap();
        step += 1;
    }
    assert_eq!(bot.pilot().seated(), Some((car, 0)));
    assert_eq!(server.shared.vehicle_of(bot.player_id()), Some((car, 0)));
    // Seated, its pose rides the vehicle, and the server keeps it in the seat.
    for more in 0..10 {
        bot.step(TICK * (step + more)).unwrap();
    }
    let pose = stored(&server, bot.player_id()).unwrap();
    let ride = pose.ride().expect("riding");
    assert_eq!((ride.model, ride.seat), (MODEL, 0));
    assert!(distance(ride.position, [30.0, 0.0, 0.0]) < PACKED);
    assert_eq!(server.shared.vehicle_of(bot.player_id()), Some((car, 0)));
}

/// An account server on loopback, with its sign-in keys for tests.
fn account_server() -> Server {
    let server = Server::bind_accounts(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_accounts(
        crate::identity::auth::portal::testing::auth(crate::store::accounts::Store::in_memory())
            .unwrap(),
    );
    server.serve_in_background();
    server
}

#[test]
fn only_a_development_server_lets_in_a_player_without_an_account() {
    let server = account_server();
    let address = server.local_addr().unwrap();
    assert!(matches!(
        Connection::join(address, "bot", ""),
        Err(Error::Ticket)
    ));
    server.develop().unwrap();
    let joined = Connection::join(address, "bot", "").expect("a development server lets it in");
    assert!(!server.shared.requires_launcher(), "and asks for no lease");
    drop(joined);
    // A server others can reach is never a development server.
    let network = MemoryNetwork::new(4);
    let (reachable, _) = serve(&network);
    assert!(reachable.develop().is_err());
    assert!(
        !reachable
            .shared
            .development
            .load(std::sync::atomic::Ordering::Acquire)
    );
}
