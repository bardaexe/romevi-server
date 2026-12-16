// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::thread;
use std::time::{Duration, Instant};

use romevi_script::Blast;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch, Refusal};
use romevi_session::entity::{Body, status};
use romevi_session::packet::ToServer;
use romevi_session::{Action, Combat, Connection, DRIVER, PlayerId, Pushed, Transform};

use super::orders::{EXPLOSION, FIRE, PROJECTILE, REFUSED};
use super::*;
use crate::{Server, ServerOptions};

const ROCKET: u32 = 4;
const MOLOTOV: u32 = 3;
const LAUNCHER: u32 = 0x9C77_67FE;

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

#[test]
fn an_explosion_is_judged_near_its_claimer_by_the_resources_rules() {
    let now = Instant::now();
    let me = PlayerId::new(1);
    let mut book = Book::default();
    let here = Some([0.0; 3]);
    assert_eq!(
        book.judge_explosion(&explosion([20.0, 0.0, 0.0]), me, here, now),
        Ok(None)
    );
    // Not in the world; a place that is not a number, or too far.
    assert_eq!(
        book.judge_explosion(&explosion([20.0, 0.0, 0.0]), me, None, now),
        Err(Refusal::Claimer)
    );
    assert_eq!(
        book.judge_explosion(&explosion([f32::NAN, 0.0, 0.0]), me, here, now),
        Err(Refusal::Place)
    );
    assert_eq!(
        book.judge_explosion(&explosion([5000.0, 0.0, 0.0]), me, here, now),
        Err(Refusal::Place)
    );
    let mut negative = explosion([1.0; 3]);
    negative.scale = -1.0;
    assert_eq!(
        book.judge_explosion(&negative, me, here, now),
        Err(Refusal::Place)
    );
    // Types forbidden one by one, or all with exceptions.
    book.rules.change(
        "test",
        &Blast::ExplosionAllowed {
            kind: Some(ROCKET),
            allowed: false,
        },
    );
    assert_eq!(
        book.judge_explosion(&explosion([1.0; 3]), me, here, now),
        Err(Refusal::Forbidden)
    );
    book.rules.change(
        "test",
        &Blast::ExplosionAllowed {
            kind: None,
            allowed: false,
        },
    );
    book.rules.change(
        "test",
        &Blast::ExplosionAllowed {
            kind: Some(ROCKET),
            allowed: true,
        },
    );
    assert_eq!(
        book.judge_explosion(&explosion([1.0; 3]), me, here, now),
        Ok(None)
    );
    let mut car = explosion([1.0; 3]);
    car.kind = 7;
    assert_eq!(
        book.judge_explosion(&car, me, here, now),
        Err(Refusal::Forbidden)
    );
    // Zones: on the ground, at any height.
    book.rules.change(
        "test",
        &Blast::Zone {
            name: "spawn".into(),
            center: [0.0, 0.0, 500.0],
            radius: Some(10.0),
        },
    );
    assert_eq!(
        book.judge_explosion(&explosion([3.0, 4.0, 0.0]), me, here, now),
        Err(Refusal::Zone)
    );
    assert_eq!(
        book.judge_explosion(&explosion([30.0, 4.0, 0.0]), me, here, now),
        Ok(None)
    );
    book.rules.change(
        "test",
        &Blast::Zone {
            name: "spawn".into(),
            center: [0.0; 3],
            radius: None,
        },
    );
    assert_eq!(
        book.judge_explosion(&explosion([3.0, 4.0, 0.0]), me, here, now),
        Ok(None)
    );
}

#[test]
fn a_detonation_ends_its_own_launch_no_farther_than_it_could_fly() {
    let now = Instant::now();
    let (me, other) = (PlayerId::new(1), PlayerId::new(2));
    let mut book = Book::default();
    let here = Some([0.0, 0.0, 0.0]);
    let id = book.judge_launch(&launch(7), me, here, now).unwrap();
    assert_eq!(book.flights(), 1);
    let mut detonation = explosion([80.0, 0.0, 0.0]);
    detonation.projectile = Some(7);
    // Another player cannot end it.
    assert_eq!(
        book.judge_explosion(&detonation, other, here, now),
        Err(Refusal::Projectile)
    );
    // 2 km away after a second: farther than it could fly.
    let mut far = detonation;
    far.at = [1400.0, 0.0, 0.0];
    assert_eq!(
        book.judge_explosion(&far, me, here, now + Duration::from_secs(1)),
        Err(Refusal::Flight)
    );
    let taken = book
        .judge_explosion(&detonation, me, here, now + Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        taken.map(|(flight, f)| (flight, f.weapon)),
        Some((id, LAUNCHER))
    );
    // It ends once.
    assert_eq!(
        book.judge_explosion(&detonation, me, here, now),
        Err(Refusal::Projectile)
    );
    // A launch is forgotten after its time.
    book.judge_launch(&launch(8), me, here, now).unwrap();
    detonation.projectile = Some(8);
    assert_eq!(
        book.judge_explosion(&detonation, me, here, now + FLIGHT_LIFE),
        Err(Refusal::Projectile)
    );
}

#[test]
fn a_launch_leaves_from_a_living_claimer_at_a_possible_speed() {
    let now = Instant::now();
    let me = PlayerId::new(1);
    let mut book = Book::default();
    let here = Some([0.0; 3]);
    assert_eq!(
        book.judge_launch(&launch(1), me, None, now),
        Err(Refusal::Claimer)
    );
    let mut away = launch(1);
    away.at = [100.0, 0.0, 0.0];
    assert_eq!(book.judge_launch(&away, me, here, now), Err(Refusal::Place));
    let mut fast = launch(1);
    fast.velocity = [900.0, 0.0, 0.0];
    assert_eq!(book.judge_launch(&fast, me, here, now), Err(Refusal::Place));
    book.rules.change(
        "test",
        &Blast::ProjectileAllowed {
            weapon: Some(LAUNCHER),
            allowed: false,
        },
    );
    assert_eq!(
        book.judge_launch(&launch(1), me, here, now),
        Err(Refusal::Forbidden)
    );
    book.rules.change(
        "test",
        &Blast::ProjectileAllowed {
            weapon: None,
            allowed: true,
        },
    );
    // At most so many in flight: the oldest goes.
    for id in 0..40 {
        book.judge_launch(&launch(id), me, here, now).unwrap();
    }
    assert_eq!(book.flights(), 32);
    book.prune(|player| player != me);
    assert_eq!(book.flights(), 0, "a player who left takes their launches");
}

#[test]
fn fires_are_judged_and_burn_whoever_comes_near() {
    let start = Instant::now();
    let (me, victim) = (PlayerId::new(1), PlayerId::new(2));
    let mut book = Book::default();
    let ground = Ignition {
        at: [10.0, 0.0, 0.0],
        on: Burning::World,
        player: None,
        vehicle: None,
        own: true,
        weapon: 0,
    };
    let here = Some([0.0; 3]);
    assert_eq!(book.judge_fire(&ground, here, None), Ok(()));
    assert_eq!(book.judge_fire(&ground, None, None), Err(Refusal::Claimer));
    let on_player = Ignition {
        on: Burning::Player,
        player: Some(2),
        ..ground
    };
    assert_eq!(
        book.judge_fire(&on_player, here, Some([11.0, 0.0, 0.0])),
        Ok(())
    );
    assert_eq!(
        book.judge_fire(&on_player, here, Some([40.0, 0.0, 0.0])),
        Err(Refusal::Target)
    );
    assert_eq!(
        book.judge_fire(&on_player, here, None),
        Err(Refusal::Target)
    );
    book.rules
        .change("test", &Blast::FireAllowed { allowed: false });
    assert_eq!(
        book.judge_fire(&ground, here, None),
        Err(Refusal::Forbidden)
    );
    book.rules
        .change("test", &Blast::FireAllowed { allowed: true });

    // A fire is kept; a player far from it is untouched.
    assert!(book.quiet());
    book.add_fire([10.0, 0.0, 0.0], Some(me), 0, start);
    assert!(!book.quiet());
    assert_eq!(
        book.exposure(victim, Some([20.0, 0.0, 0.0]), start),
        Exposure::default()
    );
    // Near it: they catch fire, blamed on whoever lit it, and burn in steps.
    let caught = book.exposure(victim, Some([11.0, 1.0, 0.5]), start);
    assert_eq!(caught.caught, Some((Some(me), 0)));
    assert_eq!(caught.damage, None);
    let step = Duration::from_millis(250);
    let mut taken = 0.0;
    let mut orders = 0;
    let mut at = start;
    for _ in 0..40 {
        at += step;
        // They run away at once: the burn goes on.
        let exposure = book.exposure(victim, Some([200.0, 0.0, 0.0]), at);
        assert_eq!(exposure.caught, None);
        if let Some((points, owner, _)) = exposure.damage {
            assert_eq!(owner, Some(me));
            assert!(points >= BURN_STEP || at >= start + BURN);
            taken += points;
            orders += 1;
        }
    }
    assert!(
        (taken - BURN_PER_SECOND * BURN.as_secs_f32()).abs() < 0.01,
        "{taken}"
    );
    assert!(orders <= 15, "{orders} orders");
    // The fire goes out after its time; the dead stop burning.
    assert!(book.ignite(victim, None, 0, at));
    assert!(!book.ignite(victim, None, 0, at), "already burning");
    assert_eq!(book.exposure(victim, None, at), Exposure::default());
    assert_eq!(
        book.exposure(victim, Some([10.0, 0.0, 0.0]), start + FIRE_LIFE),
        Exposure::default()
    );
    assert!(book.quiet());
}

#[test]
fn a_burn_its_game_reports_lasts_until_it_says_it_stopped() {
    let start = Instant::now();
    let me = PlayerId::new(1);
    let here = Some([0.0; 3]);
    let mut book = Book::default();
    assert!(!book.hooks_on(me), "hooks are off until the game says");
    book.set_hooks(me, true);
    assert!(book.hooks_on(me));
    // Fire that spread in the game, which the server never saw: a burn of nobody's.
    assert!(book.report_burning(me, true, start));
    assert!(!book.quiet());
    assert!(!book.report_burning(me, true, start), "burning already");
    let step = Duration::from_millis(250);
    let mut at = start;
    let mut taken = 0.0;
    // Ten seconds, longer than a burn of the server's own: it lasts while the game says.
    for _ in 0..40 {
        at += step;
        let exposure = book.exposure(me, here, at);
        assert_eq!(exposure.caught, None);
        if let Some((points, owner, weapon)) = exposure.damage {
            assert_eq!((owner, weapon), (None, 0));
            taken += points;
        }
    }
    assert!(
        (taken - BURN_PER_SECOND * 10.0).abs() < BURN_STEP + 0.01,
        "{taken}"
    );
    // It stopped: what was owed is settled, and nothing more.
    book.report_burning(me, false, at);
    at += step;
    let last = book.exposure(me, here, at);
    taken += last.damage.map_or(0.0, |(points, ..)| points);
    assert!((taken - BURN_PER_SECOND * 10.0).abs() < 0.01, "{taken}");
    at += step;
    assert_eq!(book.exposure(me, here, at), Exposure::default());
    assert!(book.quiet());

    // A burn of the server's own runs its time whatever the game says.
    assert!(book.ignite(me, None, 0, at));
    assert!(!book.report_burning(me, true, at));
    book.report_burning(me, false, at);
    let mut burnt = 0.0;
    for _ in 0..40 {
        at += step;
        burnt += book
            .exposure(me, here, at)
            .damage
            .map_or(0.0, |(points, ..)| points);
    }
    assert!(
        (burnt - BURN_PER_SECOND * BURN.as_secs_f32()).abs() < 0.01,
        "{burnt}"
    );
    // A dead player stops burning, whatever their game said; one who left is forgotten.
    book.report_burning(me, true, at);
    assert_eq!(book.exposure(me, None, at), Exposure::default());
    assert!(book.quiet());
    book.prune(|_| false);
    assert!(!book.hooks_on(me));
}

#[test]
fn a_projectile_is_shown_to_the_games_near_its_path() {
    // Beside the path, 50 m along it: 10 m from it.
    assert_eq!(
        path_distance([50.0, 10.0, 0.0], [0.0; 3], [40.0, 0.0, 0.0]),
        10.0
    );
    // Behind the launch.
    assert_eq!(
        path_distance([-30.0, 0.0, 0.0], [0.0; 3], [40.0, 0.0, 0.0]),
        30.0
    );
    // Beyond the path's first seconds.
    assert_eq!(
        path_distance([300.0, 0.0, 0.0], [0.0; 3], [40.0, 0.0, 0.0]),
        100.0
    );
    assert_eq!(path_distance([3.0, 4.0, 0.0], [0.0; 3], [0.0; 3]), 5.0);
}

#[test]
fn resources_set_damage_and_radius_per_type() {
    let mut rules = Rules::default();
    rules.change(
        "test",
        &Blast::ExplosionDamage {
            kind: ROCKET,
            damage: Some(40.0),
            radius: Some(20.0),
        },
    );
    assert_eq!(rules.kind(ROCKET).points(0.0, 1.0), 40.0);
    assert_eq!(rules.kind(ROCKET).radius, 20.0);
    rules.change(
        "test",
        &Blast::ExplosionDamage {
            kind: ROCKET,
            damage: None,
            radius: None,
        },
    );
    assert_eq!(rules.kind(ROCKET), kinds::of(ROCKET));
    // Orders are not rules.
    let before = rules.clone();
    rules.change(
        "test",
        &Blast::Explode {
            at: [0.0; 3],
            kind: ROCKET,
            scale: 1.0,
            owner: None,
        },
    );
    assert_eq!(rules, before);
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

const ORDERS: [&str; 5] = [EXPLOSION, PROJECTILE, FIRE, REFUSED, crate::referee::DAMAGE];

/// The next blast or damage order on a push stream, if one comes within `wait`.
fn next_order(
    stream: &romevi_session::Listener,
    wait: Duration,
) -> Option<(String, serde_json::Value)> {
    let until = Instant::now() + wait;
    while Instant::now() < until {
        if let Some(Pushed::Events(events)) = stream.wait(Duration::from_millis(50))
            && let Some(event) = events
                .into_iter()
                .find(|event| ORDERS.contains(&event.name.as_str()))
        {
            return Some((event.name, event.args[0].clone()));
        }
    }
    None
}

fn order(stream: &romevi_session::Listener) -> (String, serde_json::Value) {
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

    // It goes off 6.5 m from the victim (and 16.5 m from the thrower, out of its reach): the
    // victim's game shows it, the copy ends, and a rocket's 100 points fall to 50 there.
    let mut detonation = explosion([16.5, 0.0, 0.0]);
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
        assert_eq!(name, crate::referee::DAMAGE);
        assert_eq!(damage["target"], victim_id);
        assert_eq!(damage["attacker"], thrower_id);
        assert_eq!(damage["cause"], "explosion");
        assert_eq!(damage["health"], 100.0);
        assert_eq!(damage["dead"], false);
    }

    // A detonation of a launch that ended already is refused; only the thrower hears it.
    thrower.push(&ToServer::Explosion(detonation)).unwrap();
    let (name, refused) = order(&thrower_stream);
    assert_eq!(name, REFUSED);
    assert_eq!(refused["claim"], "explosion");
    assert_eq!(refused["code"], Refusal::Projectile as u32);

    // A grenade of the thrower's at the same place, claimed at twice its scale: taken at 1. A
    // grenade does 100 points within 2 m and nothing at 8: at 6.5 m, 25 points of 100.
    let mut grenade = explosion([16.5, 0.0, 0.0]);
    grenade.kind = 0;
    grenade.scale = 2.0;
    grenade.seen = server.shared.clock();
    thrower.push(&ToServer::Explosion(grenade)).unwrap();
    let (name, shown) = order(&victim_stream);
    assert_eq!(name, EXPLOSION);
    assert_eq!(shown["scale"], 1.0, "a claim is taken at scale 1 at most");
    assert_eq!(shown["projectile"], 0);
    let (_, damage) = order(&victim_stream);
    assert_eq!(damage["health"], 50.0);
    // A rocket at the victim's feet: the rest, and the death.
    let mut close = explosion([10.0, 0.0, 0.0]);
    close.seen = server.shared.clock();
    thrower.push(&ToServer::Explosion(close)).unwrap();
    let (_, shown) = order(&victim_stream);
    assert_eq!(shown["kind"], ROCKET);
    let (name, damage) = order(&victim_stream);
    assert_eq!(name, crate::referee::DAMAGE);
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
            .any(|(name, body)| name == crate::referee::DAMAGE && body["dead"] == true)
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
                crate::referee::DAMAGE => {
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
    assert!(heard.iter().any(|(name, _)| name == crate::referee::DAMAGE));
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
            kind: 7,
            scale: 0.5,
            owner: None,
        },
    );
    for stream in [&thrower_stream, &victim_stream] {
        let (name, shown) = order(stream);
        assert_eq!(name, EXPLOSION);
        assert_eq!(shown["kind"], 7);
        assert_eq!(shown["owner"], 0);
    }
    // A car: 80 points at the centre, at half scale 40 of 200.
    let (name, damage) = order(&victim_stream);
    assert_eq!(name, crate::referee::DAMAGE);
    assert_eq!(damage["health"], 120.0);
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
        if name == REFUSED {
            break body;
        }
    };
    assert_eq!(refused["code"], Refusal::Forbidden as u32);
    // The car's fire was kept: the server's book is not quiet.
    assert!(!server.shared.blasts.lock().unwrap().quiet());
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
    {
        let mut book = server.shared.blasts.lock().unwrap();
        for _ in 0..MAX_CLAIMS_PER_SECOND {
            book.claim(id, now);
        }
        assert!(!book.claim(id, now), "the second's claims are used up");
    }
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
    stream: &romevi_session::Listener,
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
            if name == crate::referee::DAMAGE {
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
            .all(|(name, _)| name != crate::referee::DAMAGE)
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
            .all(|(name, _)| name != crate::referee::DAMAGE)
    );
    // Fire forbidden: a game's word that its player burns is refused like a fire.
    server
        .shared
        .blast_order("test", Blast::FireAllowed { allowed: false });
    let mut thrower = thrower;
    thrower.push(&ToServer::Burning { burning: true }).unwrap();
    let refused = orders_within(&thrower_stream, Duration::from_millis(300))
        .into_iter()
        .find(|(name, _)| name == REFUSED)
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
    server
        .shared
        .put_in_vehicle(thrower.player_id, car, DRIVER)
        .unwrap();
    let generation = server.shared.with_entity(car, |e| e.generation).unwrap();
    let blown = |vehicle: u64| {
        let mut claim = explosion([5.0, 0.0, 0.0]);
        claim.kind = 7;
        claim.own = false;
        claim.vehicle = Some(vehicle);
        ToServer::Explosion(claim)
    };
    let refused = |stream: &romevi_session::Listener| {
        orders_within(stream, Duration::from_millis(300))
            .into_iter()
            .find(|(name, _)| name == REFUSED)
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
    crate::driving::told(
        vec![crate::world::entities::Happening::Destroyed { entity: car }],
        &mut decisions,
    );
    assert_eq!(decisions.resources[0].1.name, "romevi:vehicleDestroyed");
}

#[test]
fn a_resource_s_blast_rules_go_when_it_stops() {
    let mut rules = Rules::default();
    let zone = |name: &str, radius| Blast::Zone {
        name: name.into(),
        center: [0.0; 3],
        radius,
    };
    rules.change(
        "arena",
        &Blast::ExplosionAllowed {
            kind: None,
            allowed: false,
        },
    );
    rules.change(
        "arena",
        &Blast::ExplosionAllowed {
            kind: Some(2),
            allowed: true,
        },
    );
    rules.change(
        "arena",
        &Blast::ExplosionDamage {
            kind: 7,
            damage: Some(10.0),
            radius: None,
        },
    );
    rules.change(
        "arena",
        &Blast::ProjectileAllowed {
            weapon: Some(9),
            allowed: false,
        },
    );
    rules.change("arena", &Blast::FireAllowed { allowed: false });
    rules.change("arena", &zone("pit", Some(30.0)));
    rules.change("other", &zone("market", Some(20.0)));
    // A rule another resource set again is that one's.
    rules.change(
        "other",
        &Blast::ProjectileAllowed {
            weapon: None,
            allowed: false,
        },
    );
    rules.stopped("arena");
    assert!(rules.explosion_allowed(2) && rules.explosion_allowed(3));
    assert!(rules.damage.is_empty());
    assert!(rules.fire_allowed);
    assert!(
        !rules.projectile_allowed(9),
        "the other's rule for every projectile"
    );
    assert_eq!(rules.zones.keys().collect::<Vec<_>>(), ["market"]);
    rules.stopped("other");
    assert_eq!(rules, Rules::default());
}

/// A fire burns only the players of its routing bucket.
#[test]
fn a_fire_burns_only_within_its_routing_bucket() {
    let start = Instant::now();
    let (me, victim) = (PlayerId::new(1), PlayerId::new(2));
    let mut book = Book::default();
    book.add_fire_in([10.0, 0.0, 0.0], 5, Some(me), 0, start);
    let near = Some([11.0, 0.0, 0.0]);
    assert_eq!(
        book.exposure_in(victim, 0, near, start),
        Exposure::default()
    );
    assert_eq!(
        book.exposure_in(victim, 5, near, start).caught,
        Some((Some(me), 0))
    );
    // Moved to another bucket, they stop burning.
    book.moved(victim);
    let later = start + Duration::from_millis(500);
    assert_eq!(
        book.exposure_in(victim, 0, Some([200.0, 0.0, 0.0]), later),
        Exposure::default()
    );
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
    assert_eq!(name, crate::referee::DAMAGE);
    assert_eq!(damage["target"], victim_id.get());
}
