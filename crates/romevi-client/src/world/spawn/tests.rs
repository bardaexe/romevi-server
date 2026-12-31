// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use serde_json::json;

use super::environment::{clock, fuel_use, reading, time_of_day, weather_state};
use super::orders::{KEPT, ORDERS, Order, clear, orders, read};
use super::tick::{guid, keep, steps};

#[test]
fn vehicles_use_the_server_s_fuel_and_the_game_s_own_off_it() {
    let world = |extra: serde_json::Value| -> romevi_session::shared_world::Environment {
        let mut world = json!({
            "schema": 2, "id": "a".repeat(32), "seconds": 3600, "weather": 0,
            "revision": 1, "crowd": 1.0, "traffic": 1.0, "telemetry": true
        });
        for (key, value) in extra.as_object().unwrap() {
            world[key] = value.clone();
        }
        serde_json::from_value(world).unwrap()
    };
    assert_eq!(fuel_use(Some(&world(json!({"fuel_use": 0.0})))), 0.0);
    assert_eq!(fuel_use(Some(&world(json!({"fuel_use": 2.5})))), 2.5);
    assert_eq!(fuel_use(Some(&world(json!({})))), 1.0, "nothing set");
    assert_eq!(fuel_use(None), 1.0, "off a server");
}

#[test]
fn a_frozen_bucket_s_clock_stands_still() {
    use std::time::Duration;
    let mut world: romevi_session::shared_world::Environment = serde_json::from_value(json!({
        "schema": 2, "id": "a".repeat(32), "seconds": 3600, "weather": 0,
        "revision": 1, "crowd": 1.0, "traffic": 1.0, "telemetry": true,
        "bucket": 4, "frozen": true
    }))
    .unwrap();
    assert_eq!(time_of_day(&world, Duration::from_secs(10)), 3600);
    world.frozen = false;
    assert_eq!(time_of_day(&world, Duration::from_secs(10)), 3900);
    // Another bucket's reading in the same second is told apart.
    let other = romevi_session::shared_world::Environment {
        bucket: 5,
        ..world.clone()
    };
    assert_ne!(reading(&world), reading(&other));
}

#[test]
fn a_change_of_weather_is_shown_as_a_mix_that_moves_on_by_the_game_s_clock() {
    use std::time::Duration;
    let mut world: romevi_session::shared_world::Environment = serde_json::from_value(json!({
        "schema": 2, "id": "a".repeat(32), "seconds": 3600, "weather": 22,
        "revision": 1, "crowd": 1.0, "traffic": 1.0, "telemetry": true,
        "blend": { "from": 11, "elapsed_ms": 5000, "duration_ms": 20_000 }
    }))
    .unwrap();
    assert_eq!(weather_state(&world, Duration::ZERO), Some((11, 22, 0.25)));
    assert_eq!(
        weather_state(&world, Duration::from_secs(5)),
        Some((11, 22, 0.5))
    );
    // Over: the new weather alone.
    assert_eq!(
        weather_state(&world, Duration::from_secs(15)),
        Some((22, 22, 0.0))
    );
    // A change beginning is a new reading.
    let holding = romevi_session::shared_world::Environment {
        blend: None,
        ..world.clone()
    };
    assert_ne!(reading(&world), reading(&holding));
    assert_eq!(weather_state(&holding, Duration::ZERO), Some((22, 22, 0.0)));
    // The game's own weather is left alone.
    world.weather = 0;
    assert_eq!(weather_state(&world, Duration::ZERO), None);
}

#[test]
fn the_server_s_clock_runs_on_between_its_readings() {
    use std::time::Duration;
    const USUAL: f32 = romevi_session::shared_world::DEFAULT_CLOCK_SPEED;
    assert_eq!(clock(0, Duration::ZERO, USUAL), 0);
    assert_eq!(clock(0, Duration::from_secs(2), USUAL), 60);
    assert_eq!(
        clock(86_380, Duration::from_millis(500), USUAL),
        86_380 + 15
    );
    assert_eq!(clock(86_399, Duration::from_secs(1), USUAL), 29);
    assert_eq!(clock(100, Duration::from_millis(700), USUAL), 121);
    // Real time, and a day a minute, wrapping at midnight.
    assert_eq!(clock(100, Duration::from_secs(10), 1.0), 110);
    assert_eq!(clock(86_000, Duration::from_secs(1), 1440.0), 1040);
    assert_eq!(clock(0, Duration::from_secs(60), 1440.0), 0, "a whole day");
}

#[test]
fn the_clock_runs_at_the_order_s_speed_and_a_new_speed_is_a_new_reading() {
    use std::time::Duration;
    let mut world: romevi_session::shared_world::Environment = serde_json::from_value(json!({
        "schema": 2, "id": "a".repeat(32), "seconds": 3600, "weather": 0,
        "revision": 1, "crowd": 1.0, "traffic": 1.0, "telemetry": true
    }))
    .unwrap();
    assert_eq!(
        time_of_day(&world, Duration::from_secs(10)),
        3900,
        "30 until set"
    );
    world.speed = 1.0;
    assert_eq!(time_of_day(&world, Duration::from_secs(10)), 3610);
    world.speed = 1440.0;
    assert_eq!(time_of_day(&world, Duration::from_secs(10)), 18_000);
    world.frozen = true;
    assert_eq!(
        time_of_day(&world, Duration::from_secs(10)),
        3600,
        "frozen at any speed"
    );
    // Two readings that differ only in their speed are told apart.
    let slower = romevi_session::shared_world::Environment {
        speed: 2.0,
        ..world.clone()
    };
    assert_ne!(reading(&world), reading(&slower));
}

#[test]
fn the_server_s_events_become_orders_and_anything_else_is_ignored() {
    use romevi_session::order::{Armour, GiveWeapon, Spawn, Teleport};
    let spawn = romevi_session::Order::Spawn(Spawn {
        x: 1.0,
        y: 2.0,
        z: 3.0,
        heading: std::f64::consts::PI,
        token: "aabb".into(),
    });
    let order = read(&spawn).unwrap();
    assert_eq!(
        order,
        Order::Spawn {
            position: [1.0, 2.0, 3.0],
            heading: std::f64::consts::PI,
            token: "aabb".into()
        }
    );
    let ped = json!("000000000000000000000000000000A1");
    let steps = steps(&order, &ped);
    assert_eq!(steps[0].0.name(), "RESURRECT_PED");
    assert_eq!(steps[1].0.name(), "SET_ENTITY_COORDS");
    assert_eq!(
        (steps[2].0.name(), &steps[2].1),
        (
            "SET_ENTITY_HEADING",
            &vec![ped.clone(), json!(std::f64::consts::PI)]
        )
    );
    // Every step is a call the game's own check accepts.
    for (native, args) in &steps {
        let native = native.native().unwrap();
        let wire = romevi_natives::prepare(native, args).unwrap();
        let mut scratch = romevi_natives::Scratch::heap(1 << 16);
        romevi_natives::marshal(native, &wire, &mut scratch).unwrap();
    }
    let teleport = romevi_session::Order::Teleport(Teleport {
        position: [4.0, 5.0, 6.0],
        heading: None,
    });
    assert_eq!(
        read(&teleport),
        Some(Order::Teleport {
            position: [4.0, 5.0, 6.0],
            heading: None,
        })
    );
    // A weapon and armour for this game's player: SET_PED_ARMOUR, and the weapon in hand
    // once the game's give task has given it.
    let armour = read(&romevi_session::Order::Armour(Armour { amount: 100 })).unwrap();
    let weapon = read(&romevi_session::Order::GiveWeapon(GiveWeapon {
        weapon: 0x1B06_D571,
    }))
    .unwrap();
    assert_eq!(
        weapon,
        Order::Weapon {
            weapon: 0x1B06_D571
        }
    );
    for order in [&armour, &weapon] {
        for (native, args) in &super::tick::steps(order, &ped) {
            let native = native.native().unwrap();
            let wire = romevi_natives::prepare(native, args).unwrap();
            let mut scratch = romevi_natives::Scratch::heap(1 << 16);
            romevi_natives::marshal(native, &wire, &mut scratch).unwrap();
        }
    }
    assert_eq!(guid(&ped), Some(0xA1));
    let not_a_number = romevi_session::Order::Teleport(Teleport {
        position: [f32::NAN, 2.0, 3.0],
        heading: None,
    });
    for bad in [
        romevi_session::Order::GiveWeapon(GiveWeapon { weapon: 0 }),
        not_a_number,
        romevi_session::Order::Refused(romevi_session::order::Refused { target: 1, code: 1 }),
    ] {
        assert_eq!(read(&bad), None);
    }
}

#[test]
fn orders_that_wait_keep_their_order_before_any_that_came_meanwhile() {
    let teleport = |x: f64| Order::Teleport {
        position: [x, 0.0, 0.0],
        heading: None,
    };
    clear();
    // A frame took two orders and could carry neither out (not in free roam yet); a third
    // came meanwhile.
    orders(&[romevi_session::Order::Teleport(
        romevi_session::order::Teleport {
            position: [3.0, 0.0, 0.0],
            heading: None,
        },
    )]);
    keep([teleport(1.0), teleport(2.0)].into_iter());
    let waiting: Vec<Order> = ORDERS.lock().unwrap().iter().cloned().collect();
    assert_eq!(waiting, [teleport(1.0), teleport(2.0), teleport(3.0)]);
    // Past what is kept, the oldest go.
    keep((0..KEPT).map(|x| teleport(10.0 + x as f64)));
    let waiting: Vec<Order> = ORDERS.lock().unwrap().iter().cloned().collect();
    assert_eq!(waiting.len(), KEPT);
    assert_eq!(waiting.last(), Some(&teleport(3.0)));
    clear();
}

mod trips {
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::super::travel::{call, line};
    use super::super::trip::{
        ABOVE, Asks, CROSS_MIN, LAND_LIMIT, LOAD_LIMIT, NEAR, Progress, RISE, STEADY, Stage, Step,
        Trip, far, release,
    };

    const FROM: [f32; 3] = [0.0, 0.0, 10.0];
    const TO: [f32; 3] = [2000.0, -1500.0, 40.0];

    /// Step `trip` from `now` every `frame` until `until`, with `loaded` read each time; the
    /// progress of the last step and every step asked for.
    fn run(
        trip: &mut Trip,
        now: &mut Instant,
        until: Duration,
        loaded: bool,
    ) -> (Progress, Vec<Step>) {
        let frame = Duration::from_millis(100);
        let end = *now + until;
        let mut all = Vec::new();
        let mut progress = Progress::Going;
        while *now < end {
            *now += frame;
            let (steps, made) = trip.step(*now, loaded);
            all.extend(steps);
            progress = made;
            if progress != Progress::Going {
                break;
            }
        }
        (progress, all)
    }

    #[test]
    fn only_a_far_teleport_goes_in_stages() {
        assert!(!far(FROM, [100.0, 0.0, 10.0]));
        assert!(far(FROM, [NEAR, 0.0, 10.0]));
        assert!(far(FROM, TO));
        // Straight up counts too; a reading that is not a number is never taken as near.
        assert!(far(FROM, [0.0, 0.0, 10.0 + NEAR]));
        assert!(far([f32::NAN, 0.0, 0.0], TO));
    }

    #[test]
    fn a_trip_goes_up_across_down_and_lets_go_on_loaded_ground() {
        let mut now = Instant::now();
        let (mut trip, steps) = Trip::start(FROM, TO, None, now);
        let height = TO[2] + ABOVE;
        assert_eq!(trip.height, height);
        // Held, put up above where it was, the target loading.
        assert_eq!(
            steps,
            [
                Step::Freeze(true),
                Step::Place([FROM[0], FROM[1], height]),
                Step::Focus(Some(TO)),
            ]
        );
        assert_eq!(trip.asks(), Asks::Nothing);
        // Held up there for RISE, then across.
        let (steps, progress) = trip.step(now + RISE / 2, true);
        assert!(steps.is_empty() && progress == Progress::Going);
        now += RISE;
        let (steps, _) = trip.step(now, false);
        assert_eq!(
            steps,
            [Step::Place([TO[0], TO[1], height]), Step::Collision(TO)]
        );
        assert_eq!((trip.stage, trip.asks()), (Stage::Crossing, Asks::Target));
        // Loaded at once: still above for CROSS_MIN and the reading held STEADY.
        let (progress, steps) = run(&mut trip, &mut now, CROSS_MIN + STEADY, true);
        assert_eq!(progress, Progress::Down { loaded: true });
        assert_eq!(steps.last(), Some(&Step::Collision(TO)));
        assert!(steps.contains(&Step::Place(TO)));
        assert_eq!((trip.stage, trip.asks()), (Stage::Landing, Asks::Body));
        // On the target: let go once the ground around it holds.
        let (progress, steps) = run(&mut trip, &mut now, STEADY * 2, true);
        assert_eq!(progress, Progress::Landed { loaded: true });
        assert!(steps.ends_with(&release()));
        assert_eq!(release(), [Step::Freeze(false), Step::Focus(None)]);
    }

    #[test]
    fn a_flickering_reading_is_not_believed() {
        let mut now = Instant::now();
        let (mut trip, _) = Trip::start(FROM, TO, None, now);
        now += RISE;
        trip.step(now, false);
        now += CROSS_MIN;
        // Loaded and not, frame after frame: never STEADY.
        for frame in 0..20 {
            now += Duration::from_millis(100);
            let (_, progress) = trip.step(now, frame % 2 == 0);
            assert_eq!(progress, Progress::Going);
        }
    }

    #[test]
    fn every_wait_has_a_limit() {
        let mut now = Instant::now();
        let (mut trip, _) = Trip::start(FROM, TO, None, now);
        now += RISE;
        trip.step(now, false);
        // Never loaded: down after LOAD_LIMIT all the same.
        let (progress, _) = run(&mut trip, &mut now, LOAD_LIMIT * 2, false);
        assert_eq!(progress, Progress::Down { loaded: false });
        // And let go after LAND_LIMIT.
        let (progress, steps) = run(&mut trip, &mut now, LAND_LIMIT * 2, false);
        assert_eq!(progress, Progress::Landed { loaded: false });
        assert!(steps.ends_with(&release()));
        for progress in [
            Progress::Down { loaded: true },
            Progress::Down { loaded: false },
            Progress::Landed { loaded: true },
            Progress::Landed { loaded: false },
        ] {
            assert!(line(progress).unwrap().starts_with("teleport: "));
        }
        assert_eq!(line(Progress::Going), None);
    }

    #[test]
    fn a_spawn_s_arrival_lands_on_loaded_ground_or_at_the_limit() {
        let mut now = Instant::now();
        let (mut trip, steps) = Trip::arrive(TO, now);
        assert_eq!(
            steps,
            [Step::Freeze(true), Step::Place(TO), Step::Collision(TO)]
        );
        assert_eq!((trip.stage, trip.asks()), (Stage::Landing, Asks::Body));
        // Loaded: let go once it held for STEADY, not before.
        let (_, progress) = trip.step(now, true);
        assert_eq!(progress, Progress::Going);
        let (progress, steps) = run(&mut trip, &mut now, STEADY * 2, true);
        assert_eq!(progress, Progress::Landed { loaded: true });
        assert!(steps.ends_with(&release()));
        // Never loaded: let go at LAND_LIMIT all the same.
        let mut now = Instant::now();
        let (mut trip, _) = Trip::arrive(TO, now);
        let (progress, _) = run(&mut trip, &mut now, LAND_LIMIT - STEADY, false);
        assert_eq!(progress, Progress::Going);
        let (progress, steps) = run(&mut trip, &mut now, LAND_LIMIT, false);
        assert_eq!(progress, Progress::Landed { loaded: false });
        assert!(steps.ends_with(&release()));
    }

    #[test]
    fn each_step_is_a_call_the_game_s_check_accepts() {
        let body = json!("000000000000000000000000000000A1");
        let steps = [
            Step::Freeze(true),
            Step::Place(TO),
            Step::Focus(Some(TO)),
            Step::Focus(None),
            Step::Collision(TO),
        ];
        let names: Vec<&str> = steps
            .iter()
            .map(|step| call(*step, &body).0.name())
            .collect();
        assert_eq!(
            names,
            [
                "FREEZE_ENTITY_POSITION",
                "SET_ENTITY_COORDS",
                "SET_FOCUS_POS_AND_VEL",
                "CLEAR_FOCUS",
                "REQUEST_COLLISION_AT_COORD"
            ]
        );
        for step in steps {
            let (native, args) = call(step, &body);
            let native = native.native().unwrap();
            let wire = romevi_natives::prepare(native, &args).unwrap();
            let mut scratch = romevi_natives::Scratch::heap(1 << 16);
            romevi_natives::marshal(native, &wire, &mut scratch).unwrap();
        }
    }
}
