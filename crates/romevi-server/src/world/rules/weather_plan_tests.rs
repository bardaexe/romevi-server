// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A bucket's weather plan in the world's rules: a step that falls due sends the bucket's
//! players its world again.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use crate::world::buckets::MainSky;
use crate::world::routing::{MAX_PLAN_STEPS, Sky, Step};
use crate::world::rules::tests::world;

#[test]
fn buckets_a_plan_s_next_step_sends_its_players_the_new_weather() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [0.0; 3])], now);
    let sky = (Sky::NOON, now);
    world.set_player_bucket(PlayerId::new(2), 5, sky).unwrap();
    let step = |weather| Step {
        weather,
        hours: 1.0,
    };
    let steps = vec![step(4), step(6)];
    let started = world.set_bucket_weather_plan(5, (steps, Duration::ZERO), MainSky::Servers, sky);
    assert_eq!(started.unwrap().worlds, [PlayerId::new(2)]);
    // A game hour at the server's clock speed is 120 real seconds.
    let hour = Duration::from_secs(120);
    let early = world.run_weather_plans(Duration::ZERO, (Sky::NOON, now + hour / 2));
    assert!(early.worlds.is_empty());
    let next = world.run_weather_plans(Duration::ZERO, (Sky::NOON, now + hour));
    assert_eq!(next.worlds, [PlayerId::new(2)]);
    assert_eq!(
        world.entities.routing.sky(5, Sky::NOON, now + hour).weather,
        6
    );
    // Refused outside its limits, and nothing changes.
    let none = vec![step(4); MAX_PLAN_STEPS + 1];
    let refused = world.set_bucket_weather_plan(5, (none, Duration::ZERO), MainSky::Servers, sky);
    assert!(refused.is_err());
}
