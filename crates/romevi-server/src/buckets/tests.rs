// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Routing buckets: the rules of one (clock, weather, idle closing) with an injected clock, then
//! two games on a real server on loopback (QUIC), one moved to another bucket.

use std::sync::Arc;
use std::time::{Duration, Instant};

use romevi_session::entity::{Body, EntityId};
use romevi_session::packet::ToServer;
use romevi_session::{Connection, DRIVER, PlayerId, Pushed, Transform, Update};
use serde_json::Value;

use super::*;
use crate::referee::Decisions;
use crate::{Server, ServerOptions};

const SECOND: Duration = Duration::from_secs(1);
const ZERO: Sky = Sky {
    seconds: 3600,
    weather: 9,
    frozen: false,
};

#[test]
fn a_bucket_nobody_is_in_closes_after_its_idle_time_and_bucket_0_never() {
    let mut routing = Routing::default();
    let start = Instant::now();
    let (one, two) = (PlayerId::new(1), PlayerId::new(2));
    let after = Some(Duration::from_secs(300));
    assert_eq!(routing.put(one, 5, ZERO, start), 0, "everyone starts in 0");
    assert_eq!(routing.bucket_of(one), 5);
    assert_eq!(routing.bucket_of(two), 0);
    assert_eq!(routing.open_buckets(), [0, 5]);
    // Somebody is in it: it stays, however long.
    assert!(routing.idle(start + 1000 * SECOND, after).is_empty());
    // They leave: it closes 300 s after the first round that saw it empty.
    let left = start + 1000 * SECOND;
    assert_eq!(routing.put(one, 0, ZERO, left), 5);
    assert!(routing.idle(left, after).is_empty());
    assert!(routing.idle(left + 299 * SECOND, after).is_empty());
    assert_eq!(routing.idle(left + 300 * SECOND, after), [5]);
    // A bucket opened with nobody in it (an entity, a setting) counts from its opening.
    routing.open(8, ZERO, start);
    assert_eq!(routing.idle(start + 300 * SECOND, after), [8]);
    // 0: no bucket closes on its own.
    assert!(routing.idle(left + 100_000 * SECOND, None).is_empty());
    // Bucket 0 is never idle, and never closes.
    assert!(!routing.close(0));
    assert!(routing.is_open(0));
    // Closing sends whoever is left to bucket 0.
    routing.put(two, 5, ZERO, left);
    assert!(routing.close(5));
    assert!(!routing.close(5), "closed already");
    assert_eq!(routing.bucket_of(two), 0);
    // A player who leaves the server is forgotten.
    routing.put(two, 6, ZERO, left);
    routing.forget(two);
    assert_eq!(routing.bucket_of(two), 0);
}

#[test]
fn a_bucket_starts_with_bucket_0_s_sky_and_keeps_its_own() {
    let mut routing = Routing::default();
    let start = Instant::now();
    // Bucket 0 follows the server's; a bucket not open would start with it.
    assert_eq!(routing.sky(0, ZERO, start), ZERO);
    assert_eq!(routing.sky(3, ZERO, start), ZERO);
    routing.open(3, ZERO, start);
    // Its clock runs 30 times faster than real time, from bucket 0's time of its opening.
    let later = Sky {
        seconds: 3600 + 300,
        ..ZERO
    };
    assert_eq!(routing.sky(3, ZERO, start + 10 * SECOND), later);
    // Bucket 0's sky changing does not change it.
    let changed = Sky {
        seconds: 0,
        weather: 1,
        frozen: false,
    };
    assert_eq!(routing.sky(3, changed, start + 10 * SECOND), later);

    // Time: set, and wrapping at midnight.
    let before = routing.revision(3);
    assert!(routing.set_time(3, 7200, ZERO, start));
    assert_ne!(routing.revision(3), before, "a change is told apart");
    assert_eq!(routing.sky(3, ZERO, start).seconds, 7200);
    assert!(routing.set_time(3, 86_390, ZERO, start));
    assert_eq!(routing.sky(3, ZERO, start + SECOND).seconds, 20);
    // Frozen where it is; setting the time keeps it frozen; then it runs again from there.
    assert!(routing.set_time(3, 7200, ZERO, start));
    assert!(routing.freeze(3, true, ZERO, start + 10 * SECOND));
    let frozen = routing.sky(3, ZERO, start + 1000 * SECOND);
    assert_eq!((frozen.seconds, frozen.frozen), (7500, true));
    assert!(routing.set_time(3, 600, ZERO, start + 1000 * SECOND));
    assert_eq!(routing.sky(3, ZERO, start + 2000 * SECOND).seconds, 600);
    assert!(routing.freeze(3, false, ZERO, start + 2000 * SECOND));
    let running = routing.sky(3, ZERO, start + 2001 * SECOND);
    assert_eq!((running.seconds, running.frozen), (630, false));
    // Weather.
    assert!(routing.set_weather(3, 0xABCD, ZERO, start));
    assert_eq!(routing.sky(3, ZERO, start).weather, 0xABCD);
    // A setting opens a bucket that was not.
    assert!(routing.set_weather(4, 2, ZERO, start));
    assert!(routing.is_open(4));
    assert_eq!(routing.sky(4, ZERO, start).weather, 2);
    assert_ne!(routing.revision(3), routing.revision(4));

    // Bucket 0 follows the server's: none of it is set there.
    assert!(!routing.set_time(0, 10, ZERO, start));
    assert!(!routing.freeze(0, true, ZERO, start));
    assert!(!routing.set_weather(0, 1, ZERO, start));
    assert_eq!(routing.sky(0, ZERO, start), ZERO);
    // What a game in a bucket is sent of it.
    assert!(routing.set_population(4, false, ZERO, start));
    assert!(!routing.set_population(4, false, ZERO, start), "no change");
    let place = routing.place(4, ZERO, start);
    assert_eq!((place.bucket, place.population), (4, false));
    assert!(routing.populated(0) && routing.populated(99));
}

#[test]
fn lockdown_modes_and_bucket_numbers_are_read_by_word_and_number() {
    assert_eq!(Lockdown::parse("strict"), Some(Lockdown::Strict));
    assert_eq!(Lockdown::parse(" Relaxed "), Some(Lockdown::Relaxed));
    assert_eq!(Lockdown::parse("inactive"), Some(Lockdown::Inactive));
    assert_eq!(Lockdown::parse("off"), None);
    assert!(Lockdown::Inactive.vehicles() && Lockdown::Inactive.streets());
    assert!(!Lockdown::Relaxed.vehicles() && Lockdown::Relaxed.streets());
    assert!(!Lockdown::Strict.vehicles() && !Lockdown::Strict.streets());
    let mut routing = Routing::default();
    routing.set_lockdown(2, Lockdown::Strict, ZERO, Instant::now());
    assert_eq!(routing.lockdown(2), Lockdown::Strict);
    assert_eq!(routing.lockdown(0), Lockdown::Inactive);
}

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
        shared.close_bucket(&mut lobby, 4, (Sky::NOON, Instant::now()), &mut decisions)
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
        shared.close_bucket(&mut lobby, 4, (Sky::NOON, Instant::now()), &mut decisions);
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
    shared.set_bucket_weather(6, 1).unwrap();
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
    shared.set_bucket_weather(6, 1).unwrap();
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
    // Beside `romevi:world`: the defaults.
    let features = next(&stream, "romevi:features", any);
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
    let changed = next(&stream, "romevi:features", |f| {
        f["places"]["gun_shops"] == false
    });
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
fn next(stream: &romevi_session::Listener, name: &str, wanted: impl Fn(&Value) -> bool) -> Value {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Some(Pushed::Events(events)) = stream.wait(Duration::from_millis(100))
            && let Some(event) = events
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
    let world = next(&b_stream, "romevi:world", any);
    assert_eq!(world["weather"], 7);
    assert!(world.get("bucket").is_none() && world.get("frozen").is_none());
    assert!(a.sees().0.contains(&b_id));

    // Bob to bucket 5: his game is told at once, with bucket 0's weather to start with.
    assert!(shared.set_player_bucket(b_id, 5));
    assert!(
        !shared.set_player_bucket(PlayerId::new(999), 5),
        "no such player"
    );
    let world = next(&b_stream, "romevi:world", |w| w["bucket"] == 5);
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
    let answer = next(&b_stream, "romevi:proposal", any);
    assert_eq!(answer["code"], Refusal::Resource as u32);
    shared.set_bucket_lockdown(5, Lockdown::Inactive);
    // A car he brings in is in his bucket: only he sees it, and Alice may not sit in it.
    b.propose(2);
    let answer = next(&b_stream, "romevi:proposal", any);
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
    let seat = next(&a_stream, "romevi:seat", any);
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
    shared.set_bucket_weather(5, 3).unwrap();
    let world = next(&b_stream, "romevi:world", |w| w["weather"] == 3);
    assert_eq!(world["bucket"], 5);
    shared.set_bucket_time(5, 3600).unwrap();
    shared.freeze_bucket_time(5, true).unwrap();
    let world = next(&b_stream, "romevi:world", |w| w["frozen"] == true);
    assert!((3600..3700).contains(&world["seconds"].as_u64().unwrap()));
    assert_eq!(shared.bucket_sky(5).weather, 3);
    shared.set_bucket_population(5, false);
    let world = next(&b_stream, "romevi:world", |w| w["crowd"] == 0.0);
    assert_eq!(world["traffic"], 0.0);
    // Bucket 0's follow the server's.
    assert!(shared.set_bucket_time(0, 0).is_err());
    assert!(shared.set_bucket_weather(0, 0).is_err());
    assert!(shared.freeze_bucket_time(0, true).is_err());
    assert_eq!(shared.bucket_sky(0).weather, 7);

    // Deleted: Bob is back in bucket 0 out of the car, which leaves the world with the other.
    assert_eq!(shared.delete_bucket(5), Ok(true));
    let order = next(&b_stream, "romevi:seatOrder", any);
    assert_eq!(order["entity"], car.get());
    assert_eq!(order["seat"], Value::Null);
    let world = next(&b_stream, "romevi:world", |w| w.get("bucket").is_none());
    assert_eq!(world["weather"], 7);
    assert_eq!(shared.player_bucket(b_id), Some(0));
    assert!(shared.vehicles().is_empty());
    assert_eq!(shared.open_buckets(), [0]);
    assert!(a.sees().0.contains(&b_id));
    assert!(b.sees().0.contains(&a_id));
    assert_eq!(shared.delete_bucket(5), Ok(false));
}
