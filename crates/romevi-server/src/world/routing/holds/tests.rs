// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The skies resources hold for one player: whose shows, letting go, a stop and a leave.
use super::*;
use romevi_session::shared_world::{Blend, DEFAULT_CLOCK_SPEED};

const ONE: PlayerId = PlayerId::new(1);
const TWO: PlayerId = PlayerId::new(2);
/// Seconds in an hour.
const HOUR: u32 = 3600;

/// A hold at `hour` o'clock, with `weather` or the bucket's.
fn at(hour: u32, weather: Option<u32>) -> Option<Held> {
    Some(Held {
        seconds: hour * HOUR,
        weather,
    })
}

#[test]
fn the_newest_resource_s_hold_shows_and_asking_again_keeps_its_place() {
    let mut holds = SkyHolds::default();
    assert_eq!(holds.top(ONE), None);
    assert_eq!(holds.set(ONE, "first", at(8, None)), Ok(true));
    assert_eq!(holds.set(ONE, "second", at(22, Some(5))), Ok(true));
    assert_eq!(holds.top(ONE), at(22, Some(5)));
    // The first asks again: its values change, the second's hold still shows.
    assert_eq!(holds.set(ONE, "first", at(9, None)), Ok(false));
    assert_eq!(holds.top(ONE), at(22, Some(5)));
    assert_eq!(holds.of(ONE, "first"), at(9, None));
    // The same values again change nothing.
    assert_eq!(holds.set(ONE, "second", at(22, Some(5))), Ok(false));
    // The second lets go: the first's shows.
    assert_eq!(holds.set(ONE, "second", None), Ok(true));
    assert_eq!(holds.top(ONE), at(9, None));
    assert_eq!(holds.of(ONE, "second"), None);
    // Letting go of what it does not hold changes nothing.
    assert_eq!(holds.set(ONE, "second", None), Ok(false));
    assert_eq!(holds.set(TWO, "first", None), Ok(false));
    assert_eq!(holds.top(TWO), None, "another player sees nothing of it");
}

#[test]
fn a_stop_takes_only_that_resource_s_holds_and_names_whose_sky_changed() {
    let mut holds = SkyHolds::default();
    holds.set(ONE, "base", at(6, None)).unwrap();
    holds.set(ONE, "photo", at(18, Some(3))).unwrap();
    holds.set(TWO, "photo", at(12, None)).unwrap();
    holds.set(TWO, "base", at(7, None)).unwrap();
    // Player 2 sees base's hold: the stop changes nothing they see.
    assert_eq!(holds.stopped("photo"), [ONE]);
    assert_eq!(holds.top(ONE), at(6, None));
    assert_eq!(holds.top(TWO), at(7, None));
    assert_eq!(holds.of(TWO, "photo"), None);
    assert!(holds.stopped("photo").is_empty(), "nothing left of it");
    assert_eq!(holds.stopped("base"), [ONE, TWO]);
    assert_eq!((holds.top(ONE), holds.top(TWO)), (None, None));
}

#[test]
fn a_freed_seat_forgets_every_hold() {
    let mut holds = SkyHolds::default();
    holds.set(ONE, "a", at(1, None)).unwrap();
    holds.set(ONE, "b", at(2, None)).unwrap();
    holds.forget(ONE);
    assert_eq!((holds.top(ONE), holds.of(ONE, "a")), (None, None));
}

#[test]
fn a_player_s_sky_is_held_by_at_most_so_many_resources() {
    let mut holds = SkyHolds::default();
    for number in 0..MAX_SKY_HOLDS {
        holds.set(ONE, &format!("r{number}"), at(1, None)).unwrap();
    }
    assert_eq!(holds.set(ONE, "late", at(2, None)), Err(HoldRefused::Full));
    assert_eq!(holds.top(ONE), at(1, None));
    // One that holds already still changes its own.
    assert_eq!(holds.set(ONE, "r0", at(3, None)), Ok(false));
    assert!(
        HoldRefused::Full
            .word()
            .contains(&MAX_SKY_HOLDS.to_string())
    );
    assert_eq!(HoldRefused::Gone.word(), "gone");
}

#[test]
fn a_hold_stands_the_clock_still_and_keeps_the_bucket_s_weather_unless_it_names_one() {
    let blend = Blend {
        from: 2,
        elapsed_ms: 1000,
        duration_ms: 60_000,
    };
    let bucket = Sky {
        seconds: HOUR,
        weather: 9,
        frozen: false,
        blend: Some(blend),
        speed: DEFAULT_CLOCK_SPEED * 2.0,
    };
    let own = at(20, None).unwrap().over(bucket);
    assert_eq!(
        own,
        Sky {
            seconds: 20 * HOUR,
            frozen: true,
            ..bucket
        }
    );
    let named = at(20, Some(4)).unwrap().over(bucket);
    assert_eq!((named.weather, named.blend), (4, None));
    assert_eq!((named.frozen, named.speed), (true, bucket.speed));
}
