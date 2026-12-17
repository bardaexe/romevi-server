// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use serde_json::json;

use super::environment::{clock, reading, time_of_day, weather_state};
use super::orders::{KEPT, ORDERS, Order, clear, orders, read};
use super::tick::{guid, keep, steps};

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
    assert_eq!(clock(0, Duration::ZERO), 0);
    assert_eq!(clock(0, Duration::from_secs(2)), 60);
    assert_eq!(clock(86_380, Duration::from_millis(500)), 86_380 + 15);
    assert_eq!(clock(86_399, Duration::from_secs(1)), 29);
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
        ("SET_ENTITY_HEADING", &vec![ped.clone(), json!(180.0)])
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
    });
    assert_eq!(
        read(&teleport),
        Some(Order::Teleport {
            position: [4.0, 5.0, 6.0]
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
    };
    clear();
    // A frame took two orders and could carry neither out (not in free roam yet); a third
    // came meanwhile.
    orders(&[romevi_session::Order::Teleport(
        romevi_session::order::Teleport {
            position: [3.0, 0.0, 0.0],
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
