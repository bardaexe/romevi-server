// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's hold of one player's sky in the world's rules: what their game is sent, and
//! nobody else's; a stop, a bucket change and a freed seat.
use std::time::{Duration, Instant};

use romevi_session::PlayerId;

use crate::world::buckets::MainSky;
use crate::world::routing::{Held, HoldRefused, Sky};
use crate::world::rules::tests::world;

const ONE: PlayerId = PlayerId::new(1);
const TWO: PlayerId = PlayerId::new(2);
/// Seconds in an hour.
const HOUR: u32 = 3600;
/// The weather the server's own sky has in these tests.
const SERVERS_WEATHER: u32 = 7;
/// The server's own sky: noon, a weather of its own, the clock running.
const ZERO: Sky = Sky {
    weather: SERVERS_WEATHER,
    ..Sky::NOON
};

fn night(weather: Option<u32>) -> Option<Held> {
    Some(Held {
        seconds: 22 * HOUR,
        weather,
    })
}

#[test]
fn a_held_player_s_game_is_sent_the_still_clock_and_nobody_else_s() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3]), (2, [0.0; 3])], now);
    let moment = (ZERO, now);
    // Bucket 0 is the server's: a hold needs no leave of the owner's.
    assert!(
        world
            .set_bucket_time(0, 0, MainSky::Servers, moment)
            .is_err()
    );
    let held = world.set_sky_hold(ONE, "photo", night(None)).unwrap();
    assert_eq!(held.worlds, [ONE]);
    let (place, _) = world.place_of(ONE, moment);
    assert_eq!(place.sky.seconds, 22 * HOUR);
    assert!(place.sky.frozen);
    assert_eq!(place.sky.weather, SERVERS_WEATHER, "the bucket's weather");
    assert_eq!(world.place_of(TWO, moment).0.sky, ZERO);
    assert_eq!(
        world.entities.routing.sky(0, ZERO, now),
        ZERO,
        "the bucket's own"
    );
    // It stands still: later, the same time.
    let later = (ZERO, now + Duration::from_secs(600));
    assert_eq!(world.place_of(ONE, later).0.sky.seconds, 22 * HOUR);
    // A weather of its own; asking again with the same changes nothing.
    world.set_sky_hold(ONE, "photo", night(Some(3))).unwrap();
    assert_eq!(world.place_of(ONE, moment).0.sky.weather, 3);
    let again = world.set_sky_hold(ONE, "photo", night(Some(3))).unwrap();
    assert!(again.worlds.is_empty());
    assert_eq!(world.sky_hold(ONE, "photo"), night(Some(3)));
    assert_eq!(world.sky_hold(ONE, "other"), None);
    // Let go: the bucket's sky again.
    let released = world.set_sky_hold(ONE, "photo", None).unwrap();
    assert_eq!(released.worlds, [ONE]);
    assert_eq!(world.place_of(ONE, moment).0.sky, ZERO);
}

#[test]
fn a_hold_follows_its_player_into_another_bucket_and_ends_with_the_resource() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let moment = (ZERO, now);
    world.set_sky_hold(ONE, "photo", night(None)).unwrap();
    world.set_player_bucket(ONE, 5, moment).unwrap();
    world
        .set_bucket_weather(5, (9, Duration::ZERO), MainSky::Servers, moment)
        .unwrap();
    let (place, _) = world.place_of(ONE, moment);
    assert_eq!((place.bucket, place.sky.seconds), (5, 22 * HOUR));
    assert_eq!(place.sky.weather, 9, "the new bucket's weather");
    // Another resource's stop changes nothing; its own sends the world again.
    assert!(world.resource_stopped("other").worlds.is_empty());
    assert_eq!(world.resource_stopped("photo").worlds, [ONE]);
    assert!(!world.place_of(ONE, moment).0.sky.frozen);
}

#[test]
fn a_player_who_is_not_here_is_gone_and_a_freed_seat_forgets_the_hold() {
    let now = Instant::now();
    let mut world = world(&[(1, [0.0; 3])], now);
    let refused = world.set_sky_hold(TWO, "photo", night(None)).err();
    assert_eq!(refused, Some(HoldRefused::Gone));
    world.set_sky_hold(ONE, "photo", night(None)).unwrap();
    world.remove(ONE);
    assert_eq!(world.sky_hold(ONE, "photo"), None);
}
