// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_script::Blast;
use romevi_session::PlayerId;
use romevi_session::blast::{Burning, Explosion, Ignition, Launch, Refusal};

use super::book::Exposure;
use super::*;

const ROCKET: u32 = 38;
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
