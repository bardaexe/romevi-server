// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A weather plan counted on a bucket's clock, with the time passed in.
use std::time::Duration;

use super::*;

const SECOND: Duration = Duration::from_secs(1);
const CLEAR: u32 = 11;
const RAIN: u32 = 22;
const FOG: u32 = 33;
/// The server's own clock speed: a game hour in 120 real seconds.
const SPEED: f32 = 30.0;

fn clock(start: Instant, speed: f32) -> Clock {
    Clock {
        seconds: 0,
        since: start,
        frozen: false,
        speed,
    }
}

fn step(weather: u32, hours: f64) -> Step {
    Step { weather, hours }
}

/// Clear for 1 game hour, rain for 2, fog for 3.
fn plan(start: Instant) -> Plan {
    let steps = vec![step(CLEAR, 1.0), step(RAIN, 2.0), step(FOG, 3.0)];
    Plan::new(steps, start).unwrap().unwrap()
}

#[test]
fn steps_fall_due_after_their_game_hours_at_the_clock_s_speed() {
    for (speed, hour) in [(SPEED, 120 * SECOND), (60.0, 60 * SECOND)] {
        let start = Instant::now();
        let clock = clock(start, speed);
        let mut plan = plan(start);
        assert_eq!(plan.first(), CLEAR);
        assert_eq!(
            plan.due(&clock, start),
            None,
            "the first runs from the start"
        );
        assert_eq!(plan.due(&clock, start + hour - SECOND), None, "{speed}");
        assert_eq!(plan.due(&clock, start + hour), Some(RAIN), "{speed}");
        assert_eq!(plan.due(&clock, start + hour), None, "told once");
        assert!(!plan.over(&clock, start + 5 * hour));
        // Asked late, past two steps: the latest.
        let mut late = self::plan(start);
        assert_eq!(late.due(&clock, start + 4 * hour), Some(FOG));
        // The last stays: the plan is over after its hours, and nothing more falls due.
        assert_eq!(plan.due(&clock, start + 6 * hour), Some(FOG));
        assert!(plan.over(&clock, start + 6 * hour));
        assert_eq!(plan.due(&clock, start + 100 * hour), None);
    }
}

#[test]
fn a_frozen_clock_holds_the_plan_and_a_new_speed_counts_from_its_change() {
    let start = Instant::now();
    let hour = 120 * SECOND;
    let mut clock = clock(start, SPEED);
    let mut plan = plan(start);
    // Half an hour runs, then the clock stops for a long while.
    plan.read_again(&clock, start + hour / 2);
    clock.frozen = true;
    assert_eq!(plan.due(&clock, start + 100 * hour), None);
    // It runs again: half an hour more is due.
    plan.read_again(&clock, start + 100 * hour);
    clock.frozen = false;
    assert_eq!(
        plan.due(&clock, start + 100 * hour + hour / 2 - SECOND),
        None
    );
    assert_eq!(plan.due(&clock, start + 100 * hour + hour / 2), Some(RAIN));
    let at = start + 101 * hour;
    plan.read_again(&clock, at);
    clock.speed = 2.0 * SPEED;
    // Twice as fast from here: the hour and a half of rain left takes 3/4 of an hour's real time.
    let left = hour * 3 / 4;
    assert_eq!(plan.due(&clock, at + left - SECOND), None);
    assert_eq!(plan.due(&clock, at + left), Some(FOG));
}

#[test]
fn setting_the_time_skips_nothing_of_the_plan() {
    let start = Instant::now();
    let hour = 120 * SECOND;
    let mut clock = clock(start, SPEED);
    let mut plan = plan(start);
    // The time of day jumps forward by most of a day: the plan counts only what ran.
    plan.read_again(&clock, start + hour / 2);
    clock.seconds = 23 * 3600;
    clock.since = start + hour / 2;
    assert_eq!(plan.due(&clock, start + hour - SECOND), None);
    assert_eq!(plan.due(&clock, start + hour), Some(RAIN));
}

#[test]
fn the_forecast_lists_what_comes_cut_to_the_hours_asked() {
    let start = Instant::now();
    let clock = clock(start, SPEED);
    let plan = plan(start);
    let entry = |weather, starts_in, hours| Outlook {
        weather,
        starts_in,
        hours,
    };
    let quarter = start + 30 * SECOND;
    assert_eq!(
        plan.forecast(&clock, quarter, None),
        [
            entry(CLEAR, 0.0, Some(0.75)),
            entry(RAIN, 0.75, Some(2.0)),
            entry(FOG, 2.75, Some(3.0)),
        ]
    );
    // Two hours ahead: fog starts after them.
    assert_eq!(plan.forecast(&clock, quarter, Some(2.0)).len(), 2);
    // None ahead: only now.
    assert_eq!(
        plan.forecast(&clock, quarter, Some(0.0)),
        [entry(CLEAR, 0.0, Some(0.75))]
    );
    // Within the last step, and once it is over: the last weather, which stays.
    let late = start + 5 * 120 * SECOND;
    assert_eq!(
        plan.forecast(&clock, late, None),
        [entry(FOG, 0.0, Some(1.0))]
    );
    assert_eq!(
        plan.forecast(&clock, late + 120 * SECOND, None),
        [entry(FOG, 0.0, None)]
    );
}

#[test]
fn a_plan_is_refused_outside_its_limits_and_none_for_no_steps() {
    let start = Instant::now();
    assert!(Plan::new(Vec::new(), start).unwrap().is_none());
    for hours in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            Plan::new(vec![step(CLEAR, 1.0), step(RAIN, hours)], start).unwrap_err(),
            BAD_HOURS
        );
    }
    let many = vec![step(CLEAR, 1.0); MAX_PLAN_STEPS + 1];
    assert_eq!(Plan::new(many, start).unwrap_err(), TOO_MANY_STEPS);
    let most = vec![step(CLEAR, MAX_PLAN_HOURS / MAX_PLAN_STEPS as f64); MAX_PLAN_STEPS];
    assert!(Plan::new(most, start).unwrap().is_some());
    let long = vec![step(CLEAR, MAX_PLAN_HOURS), step(RAIN, 0.5)];
    assert_eq!(Plan::new(long, start).unwrap_err(), TOO_LONG);
}
