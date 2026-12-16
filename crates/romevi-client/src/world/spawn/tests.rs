// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::resource::Event;
use serde_json::json;

use super::environment::{clock, reading, time_of_day};
use super::orders::{
    ARMOUR, GIVE_WEAPON, KEPT, ORDERS, Order, SPAWN, TELEPORT, clear, orders, read,
};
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
fn the_server_s_clock_runs_on_between_its_readings() {
    use std::time::Duration;
    assert_eq!(clock(0, Duration::ZERO), 0);
    assert_eq!(clock(0, Duration::from_secs(2)), 60);
    assert_eq!(clock(86_380, Duration::from_millis(500)), 86_380 + 15);
    assert_eq!(clock(86_399, Duration::from_secs(1)), 29);
}

#[test]
fn the_server_s_events_become_orders_and_anything_else_is_ignored() {
    let spawn = Event::new(
        SPAWN,
        vec![
            json!({"x": 1.0, "y": 2.0, "z": 3.0, "heading": std::f64::consts::PI}),
            json!("aabb"),
        ],
    )
    .unwrap();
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
    assert_eq!(steps[0].0, "RESURRECT_PED");
    assert_eq!(steps[1].0, "SET_ENTITY_COORDS");
    assert_eq!(
        steps[2],
        ("SET_ENTITY_HEADING", vec![ped.clone(), json!(180.0)])
    );
    // Every step is a call the game's own check accepts.
    for (name, args) in &steps {
        let native = romevi_session::natives::table().find(name).unwrap();
        let wire = romevi_session::natives::prepare(native, args).unwrap();
        let mut scratch = romevi_session::natives::Scratch::heap(1 << 16);
        romevi_session::natives::marshal(native, &wire, &mut scratch).unwrap();
    }
    let teleport = Event::new(TELEPORT, vec![json!([4.0, 5.0, 6.0])]).unwrap();
    assert_eq!(
        read(&teleport),
        Some(Order::Teleport {
            position: [4.0, 5.0, 6.0]
        })
    );
    // A weapon and armour for this game's player: SET_PED_ARMOUR, and the weapon in hand
    // once the game's give task has given it.
    let armour = read(&Event::new(ARMOUR, vec![json!(100)]).unwrap()).unwrap();
    let weapon = read(&Event::new(GIVE_WEAPON, vec![json!(0x1B06_D571u32)]).unwrap()).unwrap();
    assert_eq!(
        weapon,
        Order::Weapon {
            weapon: 0x1B06_D571
        }
    );
    for order in [&armour, &weapon] {
        for (name, args) in &super::tick::steps(order, &ped) {
            let native = romevi_session::natives::table().find(name).unwrap();
            let wire = romevi_session::natives::prepare(native, args).unwrap();
            let mut scratch = romevi_session::natives::Scratch::heap(1 << 16);
            romevi_session::natives::marshal(native, &wire, &mut scratch).unwrap();
        }
    }
    assert_eq!(guid(&ped), Some(0xA1));
    for bad in [
        Event::new(GIVE_WEAPON, vec![json!(0)]).unwrap(),
        Event::new(GIVE_WEAPON, vec![json!(-1)]).unwrap(),
        Event::new(SPAWN, vec![json!({"x": 1.0}), json!("t")]).unwrap(),
        Event::new(TELEPORT, vec![json!([1.0, 2.0])]).unwrap(),
        Event::new("chat:message", vec![json!("hi")]).unwrap(),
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
    orders(&[Event::new(TELEPORT, vec![json!([3.0, 0.0, 0.0])]).unwrap()]);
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
