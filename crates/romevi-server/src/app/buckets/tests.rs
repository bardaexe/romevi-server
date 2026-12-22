// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Routing buckets: two games on a real server on loopback (QUIC), one moved to another bucket.

use std::sync::Arc;
use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_session::entity::{Body, EntityId};
use romevi_session::packet::ToServer;
use romevi_session::{DRIVER, PlayerId, Pushed, Transform, Update};
use serde_json::{Value, json};

use super::*;
use crate::world::buckets::{DEFAULT_IDLE, MainSky};
use crate::world::decisions::Decisions;
use crate::{Server, ServerOptions};

const SECOND: Duration = Duration::from_secs(1);

// --- on a server -----------------------------------------------------------------------------

const MODEL: u64 = 0x0123_4567_89AB_CDEF;

fn bare() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

fn at_rest(x: f32) -> Body {
    Body {
        position: [x, 0.0, 0.0],
        rotation: [0.0; 3],
        velocity: [0.0; 3],
        engine: 1000.0,
        body: 1000.0,
        flags: 0,
        doors: 0,
        damage: 0,
        inputs: Default::default(),
    }
}

/// What the resources were told, by name.
fn told(decisions: &Decisions, name: &str) -> Vec<Vec<Value>> {
    decisions
        .resources
        .iter()
        .filter(|(_, event)| event.name == name)
        .map(|(_, event)| event.args.clone())
        .collect()
}

#[test]
fn closing_a_bucket_removes_its_entities_and_tells_the_resources() {
    let server = bare();
    let shared = &server.shared;
    let car = shared.create_vehicle("test", MODEL, &at_rest(0.0)).unwrap();
    let kept = shared.create_vehicle("test", MODEL, &at_rest(5.0)).unwrap();
    assert_eq!(shared.entity_bucket(car), Some(0), "a resource's is in 0");
    shared.set_entity_bucket(car, 4).unwrap();
    assert_eq!(shared.entity_bucket(car), Some(4));
    assert_eq!(shared.open_buckets(), [0, 4]);
    assert_eq!(
        shared.set_entity_bucket(EntityId::new(9_999_999).unwrap(), 4),
        Err(Refusal::Unknown)
    );
    let mut decisions = Decisions::default();
    let moved = {
        let mut lobby = shared.lobby.lock().unwrap();
        lobby.close_bucket(4, (Sky::NOON, Instant::now()), &mut decisions)
    };
    assert!(moved.is_empty());
    assert_eq!(told(&decisions, "routingBucketClosed"), [vec![json!(4)]]);
    let removed = told(&decisions, "romevi:entityRemoved");
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0][0]["entity"], car.get());
    assert_eq!(removed[0][0]["reason"], "bucket-closed");
    assert_eq!(shared.vehicles(), [kept]);
    assert_eq!(shared.open_buckets(), [0]);
    // A bucket that was not open closes without a word; bucket 0 is refused.
    let mut decisions = Decisions::default();
    {
        let mut lobby = shared.lobby.lock().unwrap();
        lobby.close_bucket(4, (Sky::NOON, Instant::now()), &mut decisions);
    }
    assert!(decisions.resources.is_empty());
    assert!(shared.delete_bucket(0).is_err());
    assert_eq!(shared.delete_bucket(4), Ok(false));
}

#[test]
fn the_owner_s_idle_time_closes_empty_buckets() {
    let server = bare();
    let shared = &server.shared;
    assert_eq!(shared.bucket_idle(), Some(DEFAULT_IDLE));
    shared.set_bucket_weather(6, 1, None).unwrap();
    let opened = Instant::now();
    shared.close_idle_buckets(opened);
    assert_eq!(shared.open_buckets(), [0, 6]);
    shared.close_idle_buckets(opened + DEFAULT_IDLE + SECOND);
    assert_eq!(shared.open_buckets(), [0]);
    // `set routing_bucket_idle_seconds 0`: only resources close buckets.
    let set = |value: &str| {
        shared
            .convars
            .write()
            .unwrap()
            .insert("routing_bucket_idle_seconds".into(), value.into());
    };
    set("0");
    assert_eq!(shared.bucket_idle(), None);
    shared.set_bucket_weather(6, 1, None).unwrap();
    shared.close_idle_buckets(Instant::now() + 100_000 * SECOND);
    assert_eq!(shared.open_buckets(), [0, 6]);
    set("10");
    shared.close_idle_buckets(Instant::now() + 11 * SECOND);
    assert_eq!(shared.open_buckets(), [0]);
}

#[test]
fn every_game_is_told_what_exists_and_again_when_the_owner_changes_it() {
    let server = serve();
    let game = Game::join(&server, "alice", 0.0);
    let stream = game.connection.listen().unwrap();
    // Beside the order `world`: the defaults.
    let features = next(&stream, "features", any);
    let parsed = romevi_session::features::Features::parse(&features).unwrap();
    assert!(parsed.map_revealed && !parsed.map_idle_entry);
    assert!(parsed.place("gun_shops") && parsed.place("atms"));
    assert!(!parsed.place("real_estate"));
    // `set gun_shops off` on the console: sent again within a seat check.
    server
        .shared
        .convars
        .write()
        .unwrap()
        .insert("gun_shops".into(), "off".into());
    let changed = next(&stream, "features", |f| f["places"]["gun_shops"] == false);
    assert_eq!(changed["places"]["banks"], true);
    assert_eq!(changed["mapRevealed"], true);
}

/// A server on loopback (QUIC) with a world (weather 7).
fn serve() -> Server {
    let server = bare();
    server
        .set_world(std::path::Path::new(":memory:"), Some(7))
        .unwrap();
    server.serve_in_background();
    server
}

struct Game {
    connection: Connection,
    sequence: u32,
    x: f32,
}

impl Game {
    fn join(server: &Server, name: &str, x: f32) -> Self {
        let mut connection = Connection::join(server.local_addr().unwrap(), name, "").unwrap();
        connection.report_loaded(0).unwrap();
        let mut game = Self {
            connection,
            sequence: 0,
            x,
        };
        game.sync();
        game
    }

    fn sync(&mut self) -> Update {
        self.sequence += 1;
        let pose = Transform::new([self.x, 0.0, 0.0], 0.0).unwrap();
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

    /// The players and entities its view has.
    fn sees(&mut self) -> (Vec<PlayerId>, Vec<EntityId>) {
        let view = self.sync();
        (
            view.players.iter().map(|(id, _)| *id).collect(),
            view.entities.iter().map(|entity| entity.id).collect(),
        )
    }

    fn propose(&mut self, reference: u32) {
        self.connection
            .push(&ToServer::Propose {
                reference,
                model: MODEL,
                position: [self.x + 1.0, 0.0, 0.0],
                rotation: [0.0; 3],
                velocity: [0.0; 3],
                engine: 1000.0,
                body: 1000.0,
                flags: 1,
                seat: DRIVER,
            })
            .unwrap();
    }
}

/// The next event named `name` on a push stream for which `wanted` holds: its first argument.
fn next(stream: &romevi_link::Listener, name: &str, wanted: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(100))
            && let Some(event) = crate::heard::orders(packets)
                .into_iter()
                .find(|event| event.name == name && wanted(&event.args[0]))
        {
            return event.args[0].clone();
        }
    }
    panic!("no such {name} came");
}

fn any(_: &Value) -> bool {
    true
}

#[test]
fn a_player_in_another_bucket_is_in_another_world() {
    let server = serve();
    let shared = Arc::clone(&server.shared);
    let (mut a, mut b) = (
        Game::join(&server, "alice", 0.0),
        Game::join(&server, "bob", 8.0),
    );
    let (a_id, b_id) = (a.connection.player_id, b.connection.player_id);
    let (a_stream, b_stream) = (
        a.connection.listen().unwrap(),
        b.connection.listen().unwrap(),
    );
    // Bucket 0: the server's weather, no bucket named; they see each other.
    let world = next(&b_stream, "world", any);
    assert_eq!(world["weather"], 7);
    assert!(world.get("bucket").is_none() && world.get("frozen").is_none());
    assert!(a.sees().0.contains(&b_id));

    // Bob to bucket 5: his game is told at once, with bucket 0's weather to start with.
    assert!(shared.set_player_bucket(b_id, 5));
    assert!(
        !shared.set_player_bucket(PlayerId::new(999), 5),
        "no such player"
    );
    let world = next(&b_stream, "world", |w| w["bucket"] == 5);
    assert_eq!(world["weather"], 7);
    assert_eq!(shared.player_bucket(b_id), Some(5));
    assert_eq!(shared.players_in_bucket(5), [b_id]);
    assert_eq!(shared.players_in_bucket(0), [a_id]);
    assert_eq!(shared.open_buckets(), [0, 5]);
    // Standing 8 m apart, neither sees the other.
    assert!(!a.sees().0.contains(&b_id));
    assert!(!b.sees().0.contains(&a_id));

    // Relaxed lockdown: no car of his own.
    shared.set_bucket_lockdown(5, Lockdown::Relaxed);
    b.propose(1);
    let answer = next(&b_stream, "proposal", any);
    assert_eq!(answer["code"], Refusal::Resource as u32);
    shared.set_bucket_lockdown(5, Lockdown::Inactive);
    // A car he brings in is in his bucket: only he sees it, and Alice may not sit in it.
    b.propose(2);
    let answer = next(&b_stream, "proposal", any);
    assert_eq!(answer["code"], 0);
    let car = EntityId::new(answer["entity"].as_u64().unwrap()).unwrap();
    assert_eq!(shared.entity_bucket(car), Some(5));
    assert!(b.sees().1.contains(&car));
    assert!(!a.sees().1.contains(&car));
    a.connection
        .push(&ToServer::Seat {
            entity: car.get(),
            seat: 0,
        })
        .unwrap();
    let seat = next(&a_stream, "seat", any);
    assert_eq!(seat["granted"], false);
    assert_eq!(seat["code"], Refusal::Unknown as u32);
    // A resource's car in bucket 0 is Alice's world's; moved to bucket 5, Bob's.
    let parked = shared.create_vehicle("test", MODEL, &at_rest(4.0)).unwrap();
    assert!(a.sees().1.contains(&parked));
    assert!(!b.sees().1.contains(&parked));
    shared.set_entity_bucket(parked, 5).unwrap();
    assert!(!a.sees().1.contains(&parked));
    assert!(b.sees().1.contains(&parked));

    // Bucket 5's own time, weather and population, sent to Bob's game at once.
    shared.set_bucket_weather(5, 3, None).unwrap();
    let world = next(&b_stream, "world", |w| w["weather"] == 3);
    assert_eq!(world["bucket"], 5);
    shared.set_bucket_time(5, 3600).unwrap();
    shared.freeze_bucket_time(5, true).unwrap();
    let world = next(&b_stream, "world", |w| w["frozen"] == true);
    assert!((3600..3700).contains(&world["seconds"].as_u64().unwrap()));
    assert_eq!(shared.bucket_sky(5).weather, 3);
    // A change over a while: Bob's game is told from which weather, and over how long.
    shared.set_bucket_weather(5, 4, Some(30 * SECOND)).unwrap();
    let world = next(&b_stream, "world", |w| w["weather"] == 4);
    assert_eq!(world["blend"]["from"], 3);
    assert_eq!(world["blend"]["duration_ms"], 30_000);
    // `weather_change_seconds` when a resource gives no time.
    shared
        .convars
        .write()
        .unwrap()
        .insert("weather_change_seconds".into(), "20".into());
    // (The change to 4 has just begun, so 3 still shows most: the next goes to another.)
    shared.set_bucket_weather(5, 5, None).unwrap();
    let world = next(&b_stream, "world", |w| w["weather"] == 5);
    assert_eq!(world["blend"]["duration_ms"], 20_000);
    shared
        .set_bucket_weather(5, 3, Some(Duration::ZERO))
        .unwrap();
    let world = next(&b_stream, "world", |w| {
        w["weather"] == 3 && w.get("blend").is_none()
    });
    assert_eq!(world["bucket"], 5);
    shared.set_bucket_population(5, false);
    let world = next(&b_stream, "world", |w| w["crowd"] == 0.0);
    assert_eq!(world["traffic"], 0.0);
    // Bucket 0's follow the server's (`resources_set_weather_time` is off).
    assert!(shared.set_bucket_time(0, 0).is_err());
    assert!(shared.set_bucket_weather(0, 0, None).is_err());
    assert!(shared.freeze_bucket_time(0, true).is_err());
    assert_eq!(shared.bucket_sky(0).weather, 7);

    // Deleted: Bob is back in bucket 0 out of the car, which leaves the world with the other.
    assert_eq!(shared.delete_bucket(5), Ok(true));
    let order = next(&b_stream, "seatOrder", any);
    assert_eq!(order["entity"], car.get());
    assert_eq!(order["seat"], Value::Null);
    let world = next(&b_stream, "world", |w| w.get("bucket").is_none());
    assert_eq!(world["weather"], 7);
    assert_eq!(shared.player_bucket(b_id), Some(0));
    assert!(shared.vehicles().is_empty());
    assert_eq!(shared.open_buckets(), [0]);
    assert!(a.sees().0.contains(&b_id));
    assert!(b.sees().0.contains(&a_id));
    assert_eq!(shared.delete_bucket(5), Ok(false));
}

/// Every order `world` on `stream` until one for which `wanted` holds, that one last.
fn worlds_until(stream: &romevi_link::Listener, wanted: impl Fn(&Value) -> bool) -> Vec<Value> {
    let until = Instant::now() + Duration::from_secs(5);
    let mut seen = Vec::new();
    while Instant::now() < until {
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(100)) {
            for event in crate::heard::orders(packets) {
                if event.name == "world" {
                    seen.push(event.args[0].clone());
                    if wanted(&event.args[0]) {
                        return seen;
                    }
                }
            }
        }
    }
    panic!("no such world came: {seen:?}");
}

#[test]
fn resources_set_the_main_world_s_sky_only_when_the_owner_lets_them() {
    let server = serve();
    let shared = Arc::clone(&server.shared);
    let (a, b, c) = (
        Game::join(&server, "alice", 0.0),
        Game::join(&server, "bob", 8.0),
        Game::join(&server, "carol", 16.0),
    );
    let streams = [&a, &b, &c].map(|game| game.connection.listen().unwrap());
    assert!(shared.set_player_bucket(c.connection.player_id, 5));
    next(&streams[2], "world", |w| w["bucket"] == 5);
    let owner = |value: &str| {
        shared
            .convars
            .write()
            .unwrap()
            .insert("resources_set_weather_time".into(), value.into());
    };
    // Not set: the server's, and a setter says which setting would allow it.
    assert_eq!(shared.main_sky(), MainSky::Servers);
    let refused = shared.set_bucket_weather(0, 3, None).unwrap_err();
    assert!(refused.contains("resources_set_weather_time"), "{refused}");

    // On: a change over two minutes reaches both games of bucket 0, from the server's weather.
    owner("on");
    assert_eq!(shared.main_sky(), MainSky::Resources);
    shared.set_bucket_weather(0, 3, Some(120 * SECOND)).unwrap();
    for stream in &streams[..2] {
        let world = next(stream, "world", |w| w["weather"] == 3);
        assert_eq!(world["blend"]["from"], 7);
        assert_eq!(world["blend"]["duration_ms"], 120_000);
        assert!(world.get("bucket").is_none());
    }
    // A game that joins during it is sent the change from where it has got to.
    let late = Game::join(&server, "dave", 24.0);
    let late_stream = late.connection.listen().unwrap();
    let world = next(&late_stream, "world", any);
    assert_eq!(
        (world["weather"].clone(), world["blend"]["from"].clone()),
        (json!(3), json!(7))
    );
    // Bucket 5's game is sent nothing of it.
    shared.set_bucket_weather(5, 9, None).unwrap();
    let carol = worlds_until(&streams[2], |w| w["weather"] == 9);
    assert!(carol.iter().all(|w| w["weather"] != 3), "{carol:?}");

    // Time, a stopped clock and a speed arrive as `seconds`, `frozen` and `speed`.
    shared.set_bucket_time(0, 3600).unwrap();
    shared.freeze_bucket_time(0, true).unwrap();
    shared.set_bucket_speed(0, 60.0).unwrap();
    for stream in &streams[..2] {
        let world = next(stream, "world", |w| {
            w["frozen"] == true && w["speed"] == 60.0
        });
        assert!((3600..3700).contains(&world["seconds"].as_u64().unwrap()));
    }
    let sky = shared.bucket_sky(0);
    assert_eq!((sky.frozen, sky.speed), (true, 60.0));

    // Off: bucket 0 is the server's again at once, and the setters refuse.
    owner("off");
    shared.follow_main_sky();
    for stream in &streams[..2] {
        let world = next(stream, "world", |w| w["weather"] == 7);
        assert!(world.get("frozen").is_none() && world.get("speed").is_none());
        assert!(world.get("blend").is_none());
    }
    assert!(shared.set_bucket_time(0, 0).is_err());
    assert!(shared.set_bucket_speed(0, 2.0).is_err());
    assert_eq!(shared.bucket_sky(5).weather, 9, "other buckets keep theirs");
}
