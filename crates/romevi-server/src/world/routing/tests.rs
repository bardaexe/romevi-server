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
        blend: None,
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

    // Bucket 0 follows the server's: none of it is set there.
    assert!(!routing.set_time(0, 10, ZERO, start));
    assert!(!routing.freeze(0, true, ZERO, start));
    assert!(!routing.set_weather(0, (1, Duration::ZERO), ZERO, start));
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
