// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The rules of a routing bucket (clock, weather, idle closing) with an injected clock.
use super::*;

const SECOND: Duration = Duration::from_secs(1);
const ZERO: Sky = Sky {
    seconds: 3600,
    weather: 9,
    frozen: false,
    blend: None,
    speed: DEFAULT_CLOCK_SPEED,
};
/// Seconds in an hour.
const HOUR: u32 = 3600;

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
        ..ZERO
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
    assert!(routing.set_weather(3, (0xABCD, Duration::ZERO), ZERO, start));
    assert_eq!(routing.sky(3, ZERO, start).weather, 0xABCD);
    // A setting opens a bucket that was not.
    assert!(routing.set_weather(4, (2, Duration::ZERO), ZERO, start));
    assert!(routing.is_open(4));
    assert_eq!(routing.sky(4, ZERO, start).weather, 2);
    assert_ne!(routing.revision(3), routing.revision(4));
    // A change over a while: the sky says from which and how far along, until it is over.
    assert!(routing.set_weather(4, (7, 20 * SECOND), ZERO, start));
    let blend = routing.sky(4, ZERO, start + 5 * SECOND).blend.unwrap();
    assert_eq!(
        (blend.from, blend.elapsed_ms, blend.duration_ms),
        (2, 5000, 20_000)
    );
    assert_eq!(routing.sky(4, ZERO, start + 20 * SECOND).blend, None);
    assert_eq!(routing.sky(4, ZERO, start).weather, 7);

    // Bucket 0 follows the server's until something sets it.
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

#[test]
fn bucket_0_follows_the_server_s_sky_until_it_is_set_and_again_once_released() {
    let mut routing = Routing::default();
    let start = Instant::now();
    let server_at = |seconds| Sky { seconds, ..ZERO };
    // No sky of its own: the server's, whatever it is.
    assert_eq!(routing.sky(0, server_at(100), start), server_at(100));
    assert!(!routing.release_main(), "nothing to give back");
    // The first setter starts it from the server's, with the call applied.
    let before = routing.revision(0);
    assert!(routing.set_weather(0, (5, Duration::ZERO), ZERO, start));
    assert_ne!(routing.revision(0), before);
    let own = routing.sky(0, server_at(0), start + 10 * SECOND);
    assert_eq!(
        (own.weather, own.seconds, own.frozen),
        (5, 3600 + 300, false)
    );
    assert_eq!(own.speed, DEFAULT_CLOCK_SPEED);
    // A weather change over a while blends, and ends.
    assert!(routing.set_weather(0, (6, 20 * SECOND), ZERO, start));
    let blend = routing.sky(0, ZERO, start + 5 * SECOND).blend.unwrap();
    assert_eq!((blend.from, blend.elapsed_ms), (5, 5000));
    assert_eq!(routing.sky(0, ZERO, start + 20 * SECOND).blend, None);
    // With a sky of its own it is still never closed, nor idle.
    assert!(!routing.close(0));
    assert!(
        routing
            .idle(start + 100_000 * SECOND, Some(SECOND))
            .is_empty()
    );
    // Released: the server's again, with a new revision; once only.
    let own_revision = routing.revision(0);
    assert!(routing.release_main());
    assert_ne!(routing.revision(0), own_revision);
    assert_eq!(routing.sky(0, server_at(7), start), server_at(7));
    assert!(!routing.release_main());
    // Each setter gives it its own sky again from the server's.
    for set in [
        |r: &mut Routing, now| r.set_time(0, 0, ZERO, now),
        |r: &mut Routing, now| r.freeze(0, true, ZERO, now),
        |r: &mut Routing, now| r.set_speed(0, 1.0, ZERO, now),
    ] {
        routing.release_main();
        assert!(set(&mut routing, start));
        assert_ne!(routing.sky(0, server_at(7), start), server_at(7));
        assert_eq!(routing.sky(0, ZERO, start).weather, ZERO.weather);
    }
}

#[test]
fn a_clock_runs_at_its_speed_and_a_new_speed_keeps_the_time() {
    let start = Instant::now();
    for (speed, after, expected) in [
        (1.0, 10 * SECOND, 12 * HOUR + 10),
        (DEFAULT_CLOCK_SPEED, 10 * SECOND, 12 * HOUR + 300),
        (1440.0, 10 * SECOND, 12 * HOUR + 14_400),
        // A day a minute wraps at midnight: 12 h and 1440 × 40 s later is 4 h.
        (1440.0, 40 * SECOND, 4 * HOUR),
    ] {
        let mut routing = Routing::default();
        assert!(routing.set_speed(3, speed, ZERO, start));
        assert!(routing.set_time(3, 12 * HOUR, ZERO, start));
        let sky = routing.sky(3, ZERO, start + after);
        assert_eq!((sky.seconds, sky.speed), (expected, speed), "{speed}");
    }
    // A speed change goes on from where the clock is.
    let mut routing = Routing::default();
    routing.set_time(3, 0, ZERO, start);
    assert_eq!(routing.sky(3, ZERO, start + 10 * SECOND).seconds, 300);
    assert!(routing.set_speed(3, 1.0, ZERO, start + 10 * SECOND));
    assert_eq!(routing.sky(3, ZERO, start + 10 * SECOND).seconds, 300);
    assert_eq!(routing.sky(3, ZERO, start + 20 * SECOND).seconds, 310);
    // Frozen holds, through a speed change too, and runs at the new speed once started.
    assert!(routing.freeze(3, true, ZERO, start + 20 * SECOND));
    assert!(routing.set_speed(3, 60.0, ZERO, start + 30 * SECOND));
    let held = routing.sky(3, ZERO, start + 100 * SECOND);
    assert_eq!((held.seconds, held.frozen, held.speed), (310, true, 60.0));
    assert!(routing.freeze(3, false, ZERO, start + 100 * SECOND));
    assert_eq!(routing.sky(3, ZERO, start + 101 * SECOND).seconds, 370);
}

#[test]
fn a_bucket_that_opens_copies_bucket_0_as_it_is_then() {
    let mut routing = Routing::default();
    let start = Instant::now();
    routing.set_time(0, 6 * HOUR, ZERO, start);
    routing.set_speed(0, 2.0, ZERO, start);
    routing.freeze(0, true, ZERO, start);
    routing.set_weather(0, (4, Duration::ZERO), ZERO, start);
    // A change under way in bucket 0 is not copied: the new bucket holds the new weather.
    routing.set_weather(0, (8, 60 * SECOND), ZERO, start);
    routing.open(2, ZERO, start + SECOND);
    let copied = routing.sky(2, ZERO, start + 100 * SECOND);
    assert_eq!(
        (copied.seconds, copied.weather, copied.frozen, copied.speed),
        (6 * HOUR, 8, true, 2.0)
    );
    assert_eq!(copied.blend, None);
    // A bucket not open would start with bucket 0's own sky, not the server's.
    assert_eq!(routing.sky(9, ZERO, start).weather, 8);
}

/// Clear for one game hour, then rain: a plan started at `now`.
fn clear_then_rain(now: Instant) -> Option<Plan> {
    let steps = vec![
        Step {
            weather: 11,
            hours: 1.0,
        },
        Step {
            weather: 22,
            hours: 1.0,
        },
    ];
    Plan::new(steps, now).unwrap()
}

#[test]
fn a_bucket_s_plan_changes_its_weather_until_set_released_or_over() {
    let mut routing = Routing::default();
    let start = Instant::now();
    let hour = 120 * SECOND;
    let over = 10 * SECOND;
    // Its first step at once, blending in like any change.
    assert!(routing.set_weather_plan(3, (clear_then_rain(start), over), ZERO, start));
    let sky = routing.sky(3, ZERO, start);
    assert_eq!((sky.weather, sky.blend.unwrap().from), (11, ZERO.weather));
    assert_eq!(routing.forecast(3, None, ZERO, start).len(), 2);
    // The next when the first's game hour is over, with a new revision.
    assert!(
        routing
            .run_plans(over, ZERO, start + hour - SECOND)
            .is_empty()
    );
    let before = routing.revision(3);
    assert_eq!(routing.run_plans(over, ZERO, start + hour), [3]);
    assert_ne!(routing.revision(3), before);
    assert_eq!(routing.sky(3, ZERO, start + hour).weather, 22);
    // The last stays: once it is over the plan ends and the weather holds.
    assert!(routing.run_plans(over, ZERO, start + 2 * hour).is_empty());
    let held = routing.forecast(3, None, ZERO, start + 2 * hour);
    assert_eq!(held.len(), 1);
    assert_eq!((held[0].weather, held[0].hours), (22, None));
    // A frozen clock holds a plan, and SetWeather ends one.
    routing.set_weather_plan(4, (clear_then_rain(start), over), ZERO, start);
    routing.freeze(4, true, ZERO, start);
    assert!(routing.run_plans(over, ZERO, start + 10 * hour).is_empty());
    routing.set_weather(4, (33, Duration::ZERO), ZERO, start + 10 * hour);
    routing.freeze(4, false, ZERO, start + 10 * hour);
    assert!(routing.run_plans(over, ZERO, start + 20 * hour).is_empty());
    assert_eq!(routing.sky(4, ZERO, start + 20 * hour).weather, 33);
    // No plan ends one and keeps the weather; for a bucket not open it opens nothing.
    routing.set_weather_plan(4, (clear_then_rain(start), over), ZERO, start);
    assert!(!routing.set_weather_plan(4, (None, over), ZERO, start));
    assert_eq!(routing.sky(4, ZERO, start).weather, 11);
    assert!(routing.run_plans(over, ZERO, start + 10 * hour).is_empty());
    assert!(!routing.set_weather_plan(8, (None, over), ZERO, start));
    assert!(!routing.is_open(8));
}

#[test]
fn bucket_0_s_plan_starts_its_own_sky_and_ends_when_it_is_the_server_s_again() {
    let mut routing = Routing::default();
    let start = Instant::now();
    let hour = 120 * SECOND;
    // Following the server's: the server's weather, which stays.
    let server = routing.forecast(0, None, ZERO, start);
    assert_eq!((server[0].weather, server[0].hours), (ZERO.weather, None));
    // The game's own weather: nothing to forecast.
    let own = Sky { weather: 0, ..ZERO };
    assert!(routing.forecast(0, None, own, start).is_empty());
    // A plan gives it its own sky, from the server's.
    assert!(routing.set_weather_plan(0, (clear_then_rain(start), Duration::ZERO), ZERO, start));
    assert_eq!(routing.sky(0, ZERO, start).weather, 11);
    assert_eq!(
        routing.sky(0, ZERO, start + 10 * SECOND).seconds,
        3600 + 300
    );
    // Given back to the server: the plan goes with its sky.
    assert!(routing.release_main());
    assert!(
        routing
            .run_plans(Duration::ZERO, ZERO, start + hour)
            .is_empty()
    );
    assert_eq!(routing.sky(0, ZERO, start + hour), ZERO);
    // A closed bucket's plan goes with it.
    routing.set_weather_plan(5, (clear_then_rain(start), Duration::ZERO), ZERO, start);
    assert!(routing.close(5));
    assert!(
        routing
            .run_plans(Duration::ZERO, ZERO, start + hour)
            .is_empty()
    );
}
