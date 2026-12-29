// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use super::rule::{Act, Facts, LOAD_LIMIT, Rule};

const PICTURE: Facts = Facts {
    camera: false,
    waits: false,
    ready: false,
    loading: false,
    black: false,
    picture: true,
};
const RISING: Facts = Facts {
    camera: true,
    ..PICTURE
};
const IN_THE_SKY: Facts = Facts {
    waits: true,
    ..RISING
};
const LOADING: Facts = Facts {
    camera: true,
    waits: true,
    ready: false,
    loading: true,
    black: true,
    picture: false,
};

/// A way whose loading screen is up, and the time then.
fn covered() -> (Rule, Instant) {
    let start = Instant::now();
    let mut rule = Rule::new();
    assert!(rule.rise(false, start));
    assert_eq!(rule.step(&RISING, start), []);
    let up = start + Duration::from_secs(5);
    assert_eq!(rule.step(&IN_THE_SKY, up), [Act::Raise]);
    assert!(!rule.covers(&IN_THE_SKY));
    assert_eq!(rule.step(&LOADING, up), []);
    assert!(rule.covers(&LOADING));
    (rule, up)
}

#[test]
fn out_over_the_loading_screen_and_down_at_the_new_place() {
    let (mut rule, up) = covered();
    // However long the work takes, the loading screen stays.
    assert_eq!(rule.step(&LOADING, up + Duration::from_secs(600)), []);
    // The camera takes one place alone, so it hears none before the player stands there.
    rule.aim();
    assert_eq!(rule.step(&LOADING, up), []);
    rule.aim();
    rule.land(up);
    assert_eq!(rule.step(&LOADING, up), [Act::Lower]);
    // It hears it when it is to be seen.
    assert_eq!(rule.step(&LOADING, up), []);
    assert_eq!(rule.step(&IN_THE_SKY, up), []);
    assert_eq!(rule.step(&IN_THE_SKY, up), [Act::Aim]);
    // Too late for another one.
    rule.aim();
    assert_eq!(rule.step(&RISING, up), []);
    let clear = Facts {
        ready: true,
        ..RISING
    };
    assert_eq!(rule.step(&clear, up), [Act::Descend]);
    assert_eq!(rule.step(&RISING, up), []);
    assert_eq!(rule.step(&PICTURE, up), [Act::Show]);
    assert!(!rule.runs());
}

#[test]
fn a_loading_screen_the_game_takes_back_is_asked_for_again_at_once() {
    let (mut rule, up) = covered();
    let later = up + Duration::from_secs(10);
    // The switch ended the script thread that asked for it: no plain cover, the screen again.
    assert_eq!(rule.step(&IN_THE_SKY, later), [Act::RaiseAgain]);
    assert_eq!(rule.step(&IN_THE_SKY, later), []);
    assert_eq!(rule.step(&LOADING, later), []);
    assert!(rule.covers(&LOADING));
    // Taken back a second time, and this time it does not come.
    assert_eq!(rule.step(&IN_THE_SKY, later), [Act::RaiseAgain]);
    let limit = later + super::rule::SCREEN_LIMIT;
    assert_eq!(rule.step(&IN_THE_SKY, limit), [Act::Plain]);
}

#[test]
fn a_held_spawn_is_waited_for_in_the_sky_with_the_page_shown() {
    let (mut rule, up) = covered();
    assert!(rule.open(up));
    assert!(!rule.open(up));
    let later = up + Duration::from_secs(900);
    assert_eq!(rule.step(&IN_THE_SKY, later), []);
    assert!(rule.is_open());
    rule.aim();
    assert_eq!(rule.step(&IN_THE_SKY, later), []);
    rule.land(later);
    assert_eq!(rule.step(&IN_THE_SKY, later), [Act::Aim]);
    let ready = Facts {
        ready: true,
        ..RISING
    };
    assert_eq!(rule.step(&ready, later), [Act::Descend]);
    // The page was shown long ago.
    assert_eq!(rule.step(&PICTURE, later), []);
    assert!(!rule.runs());
}

#[test]
fn a_loading_screen_ended_early_leaves_the_camera_up_until_the_place_is_there() {
    let (mut rule, up) = covered();
    assert_eq!(rule.uncover(up), [], "the join is not done");
    rule.aim();
    rule.land(up);
    assert_eq!(rule.uncover(up), [Act::Lower, Act::Show]);
    assert!(rule.is_open() && !rule.wants_the_screen());
    assert_eq!(rule.step(&IN_THE_SKY, up), [Act::Aim]);
    let ready = Facts {
        ready: true,
        ..RISING
    };
    assert_eq!(rule.step(&ready, up), [Act::Descend]);
}

#[test]
fn the_server_s_own_camera_ends_ours() {
    let (mut rule, up) = covered();
    rule.open(up);
    assert_eq!(rule.cut(), [Act::Cut]);
    assert!(!rule.runs());
}

#[test]
fn without_the_camera_the_loading_screen_comes_and_goes_all_the_same() {
    let start = Instant::now();
    let mut rule = Rule::new();
    rule.rise(false, start);
    let soon = start + Duration::from_secs(1);
    assert_eq!(rule.step(&PICTURE, soon), [Act::Raise]);
    let up = Facts {
        camera: false,
        waits: false,
        ..LOADING
    };
    rule.land(soon);
    assert_eq!(rule.step(&up, soon), [Act::Lower]);
    assert_eq!(rule.step(&PICTURE, soon), []);
    assert_eq!(rule.step(&PICTURE, soon), [Act::Show]);
}

#[test]
fn a_loading_screen_that_does_not_come_is_stood_in_for_once() {
    let start = Instant::now();
    let mut rule = Rule::new();
    rule.rise(false, start);
    let at = start + Duration::from_secs(1);
    rule.step(&PICTURE, at);
    let black = Facts {
        black: true,
        picture: false,
        ..PICTURE
    };
    assert!(!rule.covers(&black));
    let late = at + Duration::from_secs(4);
    assert_eq!(rule.step(&black, late), [Act::Plain]);
    assert_eq!(rule.step(&black, late), []);
    assert!(rule.covers(&black));
}

#[test]
fn a_place_that_never_loads_does_not_keep_the_player_in_the_sky() {
    let (mut rule, up) = covered();
    rule.aim();
    rule.land(up);
    assert_eq!(rule.step(&LOADING, up), [Act::Lower]);
    let not_seen_yet = Facts {
        picture: false,
        ..IN_THE_SKY
    };
    assert_eq!(rule.step(&not_seen_yet, up), []);
    let picture_late = up + Duration::from_secs(3);
    assert_eq!(rule.step(&not_seen_yet, picture_late), []);
    assert_eq!(rule.step(&not_seen_yet, picture_late), [Act::Aim]);
    let late = up + LOAD_LIMIT;
    assert_eq!(rule.step(&RISING, late), [Act::Cut, Act::Show]);
    assert!(!rule.runs());
}

#[test]
fn a_leave_is_covered_soon_and_a_way_under_way_is_covered_again() {
    let start = Instant::now();
    let mut rule = Rule::new();
    rule.rise(true, start);
    // Not on the camera's word: the launcher waits.
    assert_eq!(rule.step(&IN_THE_SKY, start), []);
    let soon = start + Duration::from_secs(2);
    assert_eq!(rule.step(&RISING, soon), [Act::Raise]);
    // The server is lost while a page is open over the sky.
    let (mut rule, up) = covered();
    rule.open(up);
    assert!(!rule.rise(false, up));
    let soon = up + Duration::from_secs(2);
    assert_eq!(rule.step(&IN_THE_SKY, soon), [Act::Raise]);
}

/// A game that starts on a server: its first loading screen went over to the way's own, and the camera is
/// on its way up. The time is that of the change.
fn arriving() -> (Rule, Instant) {
    let start = Instant::now();
    let mut rule = Rule::new();
    assert_eq!(rule.arrive(start), [Act::RaiseAgain]);
    assert_eq!(rule.arrive(start), [], "once");
    assert!(!rule.takes_over(&RISING, start), "the first one stays");
    assert!(rule.takes_over(&LOADING, start));
    assert!(!rule.takes_over(&LOADING, start), "once");
    // The first one's end took the way's own along.
    assert_eq!(rule.step(&RISING, start), [Act::RaiseAgain]);
    assert_eq!(rule.step(&RISING, start), [], "asked for once");
    let under = Facts {
        waits: false,
        ..LOADING
    };
    assert_eq!(rule.step(&under, start), []);
    assert!(!rule.has_arrived());
    (rule, start)
}

#[test]
fn a_game_that_starts_on_a_server_shows_the_camera_coming_down() {
    let (mut rule, start) = arriving();
    rule.aim();
    rule.land(start);
    let up = start + Duration::from_secs(3);
    assert_eq!(rule.step(&LOADING, up), []);
    assert!(rule.has_arrived());
    assert_eq!(rule.show(up), [Act::Lower]);
    assert_eq!(rule.step(&IN_THE_SKY, up), []);
    assert_eq!(rule.step(&IN_THE_SKY, up), [Act::Aim]);
    let seen = Facts {
        ready: true,
        ..RISING
    };
    assert_eq!(rule.step(&seen, up), [Act::Descend]);
    assert_eq!(rule.step(&PICTURE, up), [Act::Show]);
    assert!(!rule.runs());
}

#[test]
fn the_first_loading_screen_may_take_the_ways_own_along_which_comes_again() {
    let (mut rule, start) = arriving();
    assert_eq!(rule.step(&RISING, start), [Act::RaiseAgain]);
    assert_eq!(rule.step(&RISING, start), [], "asked for once");
}

#[test]
fn the_exposure_has_its_time_however_fast_the_camera_is() {
    let (mut rule, start) = arriving();
    rule.step(&LOADING, start + Duration::from_secs(1));
    assert!(!rule.has_arrived());
    rule.step(&LOADING, start + Duration::from_secs(3));
    assert!(rule.has_arrived());
}

#[test]
fn over_a_held_spawn_it_waits_in_the_sky() {
    let (mut rule, start) = arriving();
    let up = start + Duration::from_secs(3);
    assert_eq!(rule.step(&LOADING, up), []);
    assert!(rule.has_arrived());
    assert_eq!(rule.show(up), [Act::Lower, Act::Show], "the page is there");
    assert!(rule.is_open());
    assert_eq!(rule.step(&IN_THE_SKY, up + Duration::from_secs(600)), []);
    rule.aim();
    rule.land(up);
    assert_eq!(rule.step(&IN_THE_SKY, up), [Act::Aim]);
}

#[test]
fn without_a_camera_or_a_loading_screen_the_first_one_goes_all_the_same() {
    let start = Instant::now();
    let mut rule = Rule::new();
    rule.arrive(start);
    rule.aim();
    rule.land(start);
    rule.step(&PICTURE, start + Duration::from_secs(1));
    assert!(!rule.has_arrived(), "they may still come");
    let later = start + Duration::from_secs(5);
    rule.step(&PICTURE, later);
    assert!(rule.has_arrived());
    assert_eq!(rule.show(later), [Act::Lower]);
    assert_eq!(rule.step(&PICTURE, later), []);
    assert_eq!(rule.step(&PICTURE, later), [Act::Show]);
    assert!(!rule.runs());
}
