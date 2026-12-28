// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::thread;
use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_script::Blast;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch, Refusal};
use romevi_session::entity::{Body, status};
use romevi_session::packet::ToServer;
use romevi_session::{Action, Combat, DRIVER, Pushed, Transform};

use crate::world::blasts::MAX_CLAIMS_PER_SECOND;
use crate::{Server, ServerOptions};
use romevi_session::order::{BLAST_REFUSED, DAMAGE, EXPLOSION, FIRE, PROJECTILE};

const ROCKET: u32 = 38;
const CAR: u32 = 5;
const MOLOTOV: u32 = 3;
const LAUNCHER: u32 = 0x9C77_67FE;

/// Whether an order's health is `expected`, but for rounding.
fn is_health(damage: &serde_json::Value, expected: f64) -> bool {
    (damage["health"].as_f64().unwrap() - expected).abs() < 0.5
}

fn explosion(at: [f32; 3]) -> Explosion {
    Explosion {
        seen: 0,
        kind: ROCKET,
        at,
        scale: 1.0,
        own: true,
        weapon: 0,
        projectile: None,
        vehicle: None,
    }
}

fn launch(id: u32) -> Launch {
    Launch {
        id,
        weapon: LAUNCHER,
        at: [0.0, 0.0, 1.0],
        velocity: [40.0, 0.0, 0.0],
    }
}

// --- over QUIC, with two games --------------------------------------------------------------

fn pose(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0)
        .unwrap()
        .with_action(Action::default())
        .unwrap()
        .with_combat(Some(Combat {
            weapon: LAUNCHER,
            health: 200,
            max_health: 200,
            aim: None,
        }))
        .unwrap()
}

fn serve() -> Server {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    server
}

/// Two games in the world: a thrower at x 0 and a victim at x 10.
fn two_games(server: &Server) -> (Connection, Connection) {
    let address = server.local_addr().unwrap();
    let mut thrower = Connection::join(address, "thrower", "").unwrap();
    let mut victim = Connection::join(address, "victim", "").unwrap();
    let mut sequence = 0;
    for (client, x) in [(&mut thrower, 0.0), (&mut victim, 10.0)] {
        client.report_loaded(0).unwrap();
        sequence += 1;
        client
            .synchronize_waiting(
                0,
                sequence,
                Some(pose(x)),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap();
    }
    for (client, x) in [(&mut thrower, 0.0), (&mut victim, 10.0)] {
        sequence += 1;
        client
            .synchronize_waiting(
                0,
                sequence,
                Some(pose(x)),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap();
        // Games with their hooks on, which withhold their own fire damage.
        client.push(&ToServer::Hooks { on: true }).unwrap();
    }
    (thrower, victim)
}

const ORDERS: [&str; 5] = [EXPLOSION, PROJECTILE, FIRE, BLAST_REFUSED, DAMAGE];

/// The next blast or damage order on a push stream, if one comes within `wait`.
fn next_order(
    stream: &romevi_link::Listener,
    wait: Duration,
) -> Option<(String, serde_json::Value)> {
    let until = Instant::now() + wait;
    while Instant::now() < until {
        if let Some(Pushed::Packets(packets)) = stream.wait(Duration::from_millis(50))
            && let Some(event) = crate::heard::orders(packets)
                .into_iter()
                .find(|event| ORDERS.contains(&event.name.as_str()))
        {
            return Some((event.name, event.args[0].clone()));
        }
    }
    None
}

fn order(stream: &romevi_link::Listener) -> (String, serde_json::Value) {
    next_order(stream, Duration::from_secs(5)).expect("no order came")
}

#[test]
fn explosions_are_shown_to_the_others_and_hurt_by_distance_until_death() {
    let server = serve();
    let (mut thrower, victim) = two_games(&server);
    let (thrower_stream, victim_stream) = (thrower.listen().unwrap(), victim.listen().unwrap());
    let (thrower_id, victim_id) = (thrower.player_id.get(), victim.player_id.get());

    // A rocket leaves the thrower's launcher: the victim's game flies a copy.
    thrower.push(&ToServer::Projectile(launch(1))).unwrap();
    let (name, copy) = order(&victim_stream);
    assert_eq!(name, PROJECTILE);
    assert_eq!(copy["owner"], thrower_id);
    assert_eq!(copy["weapon"], LAUNCHER);
    let flight = copy["id"].as_u64().unwrap();
    assert!(flight > 0);

    // It goes off 6 m from the victim (and 16 m from the thrower, out of its reach): the
    // victim's game shows it, the copy ends, and a rocket's 100 points fall to 57 there.
    let mut detonation = explosion([16.0, 0.0, 0.0]);
    detonation.seen = server.shared.clock();
    detonation.projectile = Some(1);
    thrower.push(&ToServer::Explosion(detonation)).unwrap();
    let (name, shown) = order(&victim_stream);
    assert_eq!(name, EXPLOSION);
    assert_eq!(shown["kind"], ROCKET);
    assert_eq!(shown["projectile"], flight);
    assert_eq!(shown["owner"], thrower_id);
    assert_eq!(shown["weapon"], LAUNCHER, "the launch names the weapon");
    for stream in [&victim_stream, &thrower_stream] {
        let (name, damage) = order(stream);
        assert_eq!(name, DAMAGE);
        assert_eq!(damage["target"], victim_id);
        assert_eq!(damage["attacker"], thrower_id);
        assert_eq!(damage["cause"], "explosion");
        assert!(is_health(&damage, 85.7), "{damage}");
        assert_eq!(damage["dead"], false);
    }

    // A detonation of a launch that ended already is refused; only the thrower hears it.
    thrower.push(&ToServer::Explosion(detonation)).unwrap();
    let (name, refused) = order(&thrower_stream);
    assert_eq!(name, BLAST_REFUSED);
    assert_eq!(refused["claim"], "explosion");
    assert_eq!(refused["code"], Refusal::Projectile as u32);

    // A grenade of the thrower's near the same place, claimed at twice its scale: taken at 1. A
    // grenade does 100 points at its centre and 37.5 at its edge, 6 m away: at 5.9 m, 38.5.
    let mut grenade = explosion([15.9, 0.0, 0.0]);
    grenade.kind = 0;
    grenade.scale = 2.0;
    grenade.seen = server.shared.clock();
    thrower.push(&ToServer::Explosion(grenade)).unwrap();
    let (name, shown) = order(&victim_stream);
    assert_eq!(name, EXPLOSION);
    assert_eq!(shown["scale"], 1.0, "a claim is taken at scale 1 at most");
    assert_eq!(shown["projectile"], 0);
    let (_, damage) = order(&victim_stream);
    assert!(is_health(&damage, 8.6), "{damage}");
    // A rocket at the victim's feet: the rest, and the death.
    let mut close = explosion([10.0, 0.0, 0.0]);
    close.seen = server.shared.clock();
    thrower.push(&ToServer::Explosion(close)).unwrap();
    let (_, shown) = order(&victim_stream);
    assert_eq!(shown["kind"], ROCKET);
    let (name, damage) = order(&victim_stream);
    assert_eq!(name, DAMAGE);
    assert_eq!(damage["health"], 0.0);
    assert_eq!(damage["dead"], true);
    // The thrower's game was told of the damage and the death, never ordered to show its own
    // explosions.
    let mut thrower_saw = Vec::new();
    while let Some((name, body)) = next_order(&thrower_stream, Duration::from_millis(500)) {
        thrower_saw.push((name, body));
    }
    assert!(thrower_saw.iter().all(|(name, _)| name != EXPLOSION));
    assert!(
        thrower_saw
            .iter()
            .any(|(name, body)| name == DAMAGE && body["dead"] == true)
    );
    // Dead, the victim takes no more.
    let mut again = explosion([10.0, 0.0, 0.0]);
    again.seen = server.shared.clock();
    thrower.push(&ToServer::Explosion(again)).unwrap();
    let (name, _) = order(&victim_stream);
    assert_eq!(name, EXPLOSION);
    assert_eq!(next_order(&victim_stream, Duration::from_millis(500)), None);
}

#[test]
fn a_fire_burns_the_player_who_comes_near_it_and_is_shown_to_the_others() {
    let server = serve();
    let (mut thrower, mut victim) = two_games(&server);
    let (thrower_stream, victim_stream) = (thrower.listen().unwrap(), victim.listen().unwrap());
    let victim_id = victim.player_id.get();
    // A molotov's fire on the ground beside the victim.
    thrower
        .push(&ToServer::Fire(Ignition {
            at: [11.0, 0.0, 0.0],
            on: Burning::World,
            player: None,
            vehicle: None,
            own: true,
            weapon: MOLOTOV,
        }))
        .unwrap();
    let (name, shown) = order(&victim_stream);
    assert_eq!(name, FIRE);
    assert_eq!(shown["player"], 0);
    assert_eq!(shown["owner"], thrower.player_id.get());
    // The victim's game keeps syncing where it stands: it catches fire, every game is told,
    // and it burns in steps, blamed on the thrower.
    let mut sequence = 100;
    let mut caught = false;
    let mut health = 200.0;
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until && health > 150.0 {
        sequence += 1;
        victim
            .synchronize_waiting(
                0,
                sequence,
                Some(pose(10.0)),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap();
        while let Some((name, body)) = next_order(&victim_stream, Duration::from_millis(60)) {
            match name.as_str() {
                FIRE => {
                    assert_eq!(body["player"], victim_id);
                    caught = true;
                }
                DAMAGE => {
                    assert_eq!(body["cause"], "fire");
                    assert_eq!(body["attacker"], thrower.player_id.get());
                    let left = body["health"].as_f64().unwrap();
                    assert!(left < health);
                    health = left;
                }
                _ => {}
            }
        }
    }
    assert!(caught, "the victim caught fire");
    assert!(health <= 150.0, "burning took {}", 200.0 - health);
    // The thrower's game heard of the burning and the damage too.
    let mut heard = Vec::new();
    while let Some((name, body)) = next_order(&thrower_stream, Duration::from_millis(300)) {
        heard.push((name, body));
    }
    assert!(
        heard
            .iter()
            .any(|(name, body)| name == FIRE && body["player"] == victim_id)
    );
    assert!(heard.iter().any(|(name, _)| name == DAMAGE));
}

#[test]
fn a_resource_s_explosion_and_rules_go_through_the_same_referee() {
    let server = serve();
    let (thrower, victim) = two_games(&server);
    let (thrower_stream, victim_stream) = (thrower.listen().unwrap(), victim.listen().unwrap());
    // The server's own explosion beside the victim, blamed on nobody: every game in range
    // shows it, the claimer's too (there is none).
    server.shared.blast_order(
        "test",
        Blast::Explode {
            at: [10.0, 0.0, 0.0],
            kind: CAR,
            scale: 0.5,
            owner: None,
        },
    );
    for stream in [&thrower_stream, &victim_stream] {
        let (name, shown) = order(stream);
        assert_eq!(name, EXPLOSION);
        assert_eq!(shown["kind"], CAR);
        assert_eq!(shown["owner"], 0);
    }
    // A car: 100 points at the centre, at half scale 50: 100 of 200.
    let (name, damage) = order(&victim_stream);
    assert_eq!(name, DAMAGE);
    assert_eq!(damage["health"], 100.0);
    assert_eq!(damage["attacker"], 0);
    // Rockets forbidden: the thrower's claim is refused and no one else hears of it.
    server.shared.blast_order(
        "test",
        Blast::ExplosionAllowed {
            kind: Some(ROCKET),
            allowed: false,
        },
    );
    let mut thrower = thrower;
    let mut rocket = explosion([10.0, 0.0, 0.0]);
    rocket.seen = server.shared.clock();
    thrower.push(&ToServer::Explosion(rocket)).unwrap();
    // Drain the car's damage order on the thrower's stream first.
    let refused = loop {
        let (name, body) = order(&thrower_stream);
        if name == BLAST_REFUSED {
            break body;
        }
    };
    assert_eq!(refused["code"], Refusal::Forbidden as u32);
    // The car's fire was kept: the server's book is not quiet.
    assert!(!server.shared.world(|world| world.blasts.quiet()));
    assert_eq!(next_order(&victim_stream, Duration::from_millis(300)), None);
}

#[test]
fn claims_past_the_rate_are_refused() {
    let server = serve();
    let (mut thrower, _victim) = two_games(&server);
    // The second's claims, used up at once on the server's side: a round trip per claim may take
    // longer than the second on a slow machine, which would let the window pass.
    let id = thrower.player_id;
    let now = Instant::now();
    server.shared.world(|world| {
        let book = &mut world.blasts;
        for _ in 0..MAX_CLAIMS_PER_SECOND {
            book.claim(id, now);
        }
        assert!(!book.claim(id, now), "the second's claims are used up");
    });
    let refused = (0..5)
        .filter(|_| {
            thrower
                .push(&ToServer::Explosion(explosion([500.0, 0.0, 0.0])))
                .is_err()
        })
        .count();
    assert!(refused >= 1, "{refused} refused");
}

/// The orders on a stream within `wait`.
fn orders_within(
    stream: &romevi_link::Listener,
    wait: Duration,
) -> Vec<(String, serde_json::Value)> {
    let mut out = Vec::new();
    while let Some(order) = next_order(stream, wait) {
        out.push(order);
    }
    out
}

#[test]
fn a_game_says_its_player_burns_and_without_hooks_the_server_does_not_burn_them() {
    let server = serve();
    let (thrower, mut victim) = two_games(&server);
    let (thrower_stream, victim_stream) = (thrower.listen().unwrap(), victim.listen().unwrap());
    let victim_id = victim.player_id.get();
    // Fire spread to the victim in their game: the others show them burning, and the server
    // burns them while their game says so, blamed on nobody.
    victim.push(&ToServer::Burning { burning: true }).unwrap();
    let (name, shown) = order(&thrower_stream);
    assert_eq!(name, FIRE);
    assert_eq!(shown["player"], victim_id);
    assert_eq!(shown["owner"], 0);
    let mut sequence = 100;
    let mut health = 200.0;
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until && health > 180.0 {
        sequence += 1;
        victim
            .synchronize_waiting(
                0,
                sequence,
                Some(pose(10.0)),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap();
        for (name, body) in orders_within(&victim_stream, Duration::from_millis(60)) {
            if name == DAMAGE {
                assert_eq!(body["cause"], "fire");
                assert_eq!(body["attacker"], 0);
                health = body["health"].as_f64().unwrap();
            }
        }
    }
    assert!(health <= 180.0, "burning took {}", 200.0 - health);
    // It stopped: once what was owed is settled, syncs take nothing.
    victim.push(&ToServer::Burning { burning: false }).unwrap();
    for _ in 0..2 {
        sequence += 1;
        victim
            .synchronize_waiting(
                0,
                sequence,
                Some(pose(10.0)),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap();
    }
    orders_within(&victim_stream, Duration::from_millis(200));
    for _ in 0..5 {
        sequence += 1;
        victim
            .synchronize_waiting(
                0,
                sequence,
                Some(pose(10.0)),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap();
        thread::sleep(Duration::from_millis(100));
    }
    assert!(
        orders_within(&victim_stream, Duration::from_millis(200))
            .iter()
            .all(|(name, _)| name != DAMAGE)
    );

    // A game without hooks hurts its player with its own fire: the server's fire is shown
    // there, and burns them in no order of the server's.
    victim.push(&ToServer::Hooks { on: false }).unwrap();
    server.shared.blast_order(
        "test",
        Blast::Ignite {
            at: [10.0, 0.0, 0.0],
            owner: None,
            player: Some(victim_id),
        },
    );
    let (name, shown) = order(&victim_stream);
    assert_eq!(name, FIRE);
    assert_eq!(shown["player"], victim_id);
    victim.push(&ToServer::Burning { burning: true }).unwrap();
    for _ in 0..10 {
        sequence += 1;
        victim
            .synchronize_waiting(
                0,
                sequence,
                Some(pose(10.0)),
                &[],
                std::time::Duration::from_secs(5),
            )
            .unwrap();
        thread::sleep(Duration::from_millis(100));
    }
    assert!(
        orders_within(&victim_stream, Duration::from_millis(200))
            .iter()
            .all(|(name, _)| name != DAMAGE)
    );
    // Fire forbidden: a game's word that its player burns is refused like a fire.
    server
        .shared
        .blast_order("test", Blast::FireAllowed { allowed: false });
    let mut thrower = thrower;
    thrower.push(&ToServer::Burning { burning: true }).unwrap();
    let refused = orders_within(&thrower_stream, Duration::from_millis(300))
        .into_iter()
        .find(|(name, _)| name == BLAST_REFUSED)
        .expect("refused");
    assert_eq!(refused.1["claim"], "fire");
    assert_eq!(refused.1["code"], Refusal::Forbidden as u32);
}

#[test]
fn only_the_game_that_simulates_a_vehicle_may_blow_it_up_and_it_is_a_wreck() {
    let server = serve();
    let (mut thrower, mut victim) = two_games(&server);
    let (thrower_stream, victim_stream) = (thrower.listen().unwrap(), victim.listen().unwrap());
    // A car at x 5 that the thrower drives: the thrower's game simulates it.
    let car = server
        .shared
        .create_vehicle("test", 0x0123_4567, &Body::at([5.0, 0.0, 0.0], 0.0))
        .unwrap();
    let (now, spawn) = (Instant::now(), server.shared.requires_spawn());
    server
        .shared
        .decide(|world| world.put_in_vehicle(thrower.player_id, (car, DRIVER), now, spawn))
        .unwrap();
    let generation = server.shared.with_entity(car, |e| e.generation).unwrap();
    let blown = |vehicle: u64| {
        let mut claim = explosion([5.0, 0.0, 0.0]);
        claim.kind = 7;
        claim.own = false;
        claim.vehicle = Some(vehicle);
        ToServer::Explosion(claim)
    };
    let refused = |stream: &romevi_link::Listener| {
        orders_within(stream, Duration::from_millis(300))
            .into_iter()
            .find(|(name, _)| name == BLAST_REFUSED)
            .map(|(_, body)| body)
    };
    // Not by a game that does not simulate it, nor a vehicle that does not exist.
    victim.push(&blown(u64::from(car.get()))).unwrap();
    let no = refused(&victim_stream).expect("refused");
    assert_eq!(
        (no["claim"].as_str(), no["code"].as_u64()),
        (Some("explosion"), Some(Refusal::Vehicle as u64))
    );
    thrower.push(&blown(u64::from(car.get()) + 1000)).unwrap();
    assert_eq!(
        refused(&thrower_stream).expect("refused")["code"],
        Refusal::Vehicle as u32
    );
    victim
        .push(&ToServer::Fire(Ignition {
            at: [5.0, 0.0, 0.0],
            on: Burning::Vehicle,
            player: None,
            vehicle: Some(u64::from(car.get())),
            own: false,
            weapon: 0,
        }))
        .unwrap();
    assert_eq!(refused(&victim_stream).expect("refused")["claim"], "fire");
    assert!(!server.shared.lobby.lock().unwrap().entities.destroyed(car));

    // By the simulating game: shown to the others naming the car, which is a wreck now, as
    // that game has it (no new generation for it to take up).
    thrower.push(&blown(u64::from(car.get()))).unwrap();
    let (name, shown) = order(&victim_stream);
    assert_eq!(name, EXPLOSION);
    assert_eq!(shown["vehicle"], car.get());
    assert!(server.shared.lobby.lock().unwrap().entities.destroyed(car));
    let (flags, engine, after) = server
        .shared
        .with_entity(car, |e| (e.body.flags, e.body.engine, e.generation))
        .unwrap();
    assert_eq!(flags & status::DESTROYED, status::DESTROYED);
    assert_eq!(flags & status::ENGINE, 0);
    assert_eq!((engine, after), (-4000, generation));
    // Its fire, from the same game, is taken.
    thrower
        .push(&ToServer::Fire(Ignition {
            at: [5.0, 0.0, 0.0],
            on: Burning::Vehicle,
            player: None,
            vehicle: Some(u64::from(car.get())),
            own: false,
            weapon: 0,
        }))
        .unwrap();
    let fire = orders_within(&victim_stream, Duration::from_millis(500))
        .into_iter()
        .find(|(name, _)| name == FIRE)
        .expect("the fire is shown");
    assert_eq!(fire.1["vehicle"], car.get());
    // Resources hear of the wreck.
    let mut decisions = crate::world::decisions::Decisions::default();
    crate::world::rules::told(
        vec![crate::world::entities::Happening::Destroyed { entity: car }],
        &mut decisions,
    );
    assert_eq!(decisions.resources[0].1.name, "romevi:vehicleDestroyed");
}

/// An explosion is shown to and hurts only the games of its claimer's routing bucket.
#[test]
fn an_explosion_reaches_only_its_routing_bucket() {
    let server = serve();
    let (mut thrower, victim) = two_games(&server);
    let victim_stream = victim.listen().unwrap();
    let (thrower_id, victim_id) = (thrower.player_id, victim.player_id);
    assert!(server.shared.set_player_bucket(victim_id, 3));
    let mut blast = explosion([10.0, 0.0, 0.0]);
    blast.seen = server.shared.clock();
    thrower.push(&ToServer::Explosion(blast)).unwrap();
    assert_eq!(next_order(&victim_stream, Duration::from_millis(500)), None);
    // In the same bucket, it reaches them.
    assert!(server.shared.set_player_bucket(thrower_id, 3));
    let mut blast = explosion([10.0, 0.0, 0.0]);
    blast.seen = server.shared.clock();
    thrower.push(&ToServer::Explosion(blast)).unwrap();
    let (name, _) = order(&victim_stream);
    assert_eq!(name, EXPLOSION);
    let (name, damage) = order(&victim_stream);
    assert_eq!(name, DAMAGE);
    assert_eq!(damage["target"], victim_id.get());
}
