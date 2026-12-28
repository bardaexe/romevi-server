// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The order of a photo from a place, with the clock passed in.

use super::*;

const PLACE: Place = Place {
    from: [1.0, 2.0, 30.0],
    look_at: [1.0, 12.0, 30.0],
    field_of_view: 50.0,
};

fn photo(id: u64) -> Photo {
    Photo {
        id,
        width: 320,
        place: PLACE,
    }
}

fn later(start: Instant, millis: u64) -> Instant {
    start + Duration::from_millis(millis)
}

/// A present with nothing failing.
fn step(hold: &mut Hold, now: Instant) -> Step {
    let (step, failure) = hold.at_present(now);
    assert_eq!(failure, None);
    step
}

/// The camera asked for, with nothing failing.
fn camera(hold: &mut Hold, now: Instant) -> Option<Place> {
    let (place, failure) = hold.camera(None, now);
    assert_eq!(failure, None);
    place
}

/// A hold whose photo began at `start` and whose camera shows.
fn shown(start: Instant) -> Hold {
    let mut hold = Hold::new();
    assert!(hold.begin(photo(7), start));
    assert_eq!(
        camera(&mut hold, start),
        None,
        "no camera before the view is kept"
    );
    assert_eq!(step(&mut hold, start), Step::Keep);
    assert_eq!(camera(&mut hold, start), Some(PLACE));
    assert_eq!(step(&mut hold, start), Step::Cover);
    assert_eq!(hold.camera_said(Said::Shown), None);
    hold
}

#[test]
fn the_photo_taken_is_the_one_from_the_place_that_was_asked_for() {
    let ask = photo(7).ask();
    let parts = romevi_session::photo::parts(&ask, 320, 180, &[0; 10]).unwrap();
    assert!(
        parts.iter().all(|part| part.placed),
        "or the server refuses it"
    );
}

#[test]
fn the_usual_order_keeps_covers_takes_and_lets_go_once_the_view_is_back() {
    let start = Instant::now();
    let mut hold = shown(start);
    for _ in 1..SETTLE_PRESENTS {
        assert_eq!(step(&mut hold, start), Step::Cover, "the camera settles");
    }
    assert_eq!(step(&mut hold, start), Step::Take(photo(7)));
    assert_eq!(
        camera(&mut hold, start),
        None,
        "the camera goes once the photo is taken"
    );
    assert_eq!(step(&mut hold, start), Step::Cover, "covered until it went");
    assert_eq!(hold.camera_said(Said::Shown), None);
    assert_eq!(step(&mut hold, start), Step::Cover);
    assert_eq!(hold.camera_said(Said::Gone), None);
    for _ in 1..SETTLE_PRESENTS {
        assert_eq!(
            step(&mut hold, start),
            Step::Cover,
            "the own view comes back"
        );
    }
    assert_eq!(step(&mut hold, start), Step::LetGo);
    assert!(!hold.busy());
    assert_eq!(step(&mut hold, start), Step::Nothing);
}

#[test]
fn a_camera_that_never_comes_fails_the_photo_and_goes_back() {
    let start = Instant::now();
    let mut hold = Hold::new();
    hold.begin(photo(3), start);
    step(&mut hold, start);
    let failure = hold.camera_said(Said::Missing("no script camera"));
    assert_eq!(
        failure,
        Some(Failure {
            id: 3,
            why: "no script camera".into()
        })
    );
    assert_eq!(camera(&mut hold, start), None);
    assert_eq!(step(&mut hold, start), Step::Cover);
    hold.camera_said(Said::Gone);
    for _ in 1..SETTLE_PRESENTS {
        step(&mut hold, start);
    }
    assert_eq!(step(&mut hold, start), Step::LetGo);
}

#[test]
fn after_the_photo_deadline_there_is_no_photo_only_the_way_back() {
    let start = Instant::now();
    let mut hold = shown(start);
    let late = later(start, PHOTO_WITHIN.as_millis() as u64);
    let (step_now, failure) = hold.at_present(late);
    assert_eq!(
        failure.map(|failure| failure.why),
        Some(TOO_SLOW.to_owned())
    );
    assert_eq!(step_now, Step::Cover, "covered while the camera goes");
    assert_eq!(camera(&mut hold, late), None);
    for _ in 0..SETTLE_PRESENTS * 2 {
        assert!(
            !matches!(step(&mut hold, late), Step::Take(_)),
            "never taken"
        );
    }
    assert!(hold.busy(), "waits for the camera to go");
}

#[test]
fn after_the_screen_deadline_the_screen_is_let_go_whatever_shows() {
    let start = Instant::now();
    let mut hold = shown(start);
    let (_, failure) = hold.at_present(later(start, PHOTO_WITHIN.as_millis() as u64));
    assert!(failure.is_some());
    // The world never says the camera went.
    let end = later(start, SCREEN_WITHIN.as_millis() as u64);
    assert_eq!(
        hold.at_present(end),
        (Step::LetGo, None),
        "failed once only"
    );
    assert_eq!(
        hold.camera(None, end),
        (None, None),
        "the camera is not wanted"
    );
    assert!(hold.busy(), "still busy while the world shows a camera");
    hold.camera_said(Said::Gone);
    assert!(!hold.busy());
}

#[test]
fn a_second_ask_while_one_runs_waits() {
    let start = Instant::now();
    let mut hold = shown(start);
    assert!(!hold.begin(photo(8), start));
    assert_eq!(camera(&mut hold, start), Some(PLACE), "the first goes on");
}

#[test]
fn the_player_leaving_mid_photo_fails_it_and_takes_the_camera_away() {
    let start = Instant::now();
    let mut hold = shown(start);
    let (place, failure) = hold.camera(Some("the player left the world"), start);
    assert_eq!(place, None);
    assert_eq!(failure.map(|failure| failure.id), Some(7));
    let (place, failure) = hold.camera(Some("the player left the world"), start);
    assert_eq!((place, failure), (None, None), "said once");
    assert_eq!(step(&mut hold, start), Step::Cover);
    hold.camera_said(Said::Gone);
    for _ in 1..SETTLE_PRESENTS {
        step(&mut hold, start);
    }
    assert_eq!(step(&mut hold, start), Step::LetGo);
}

#[test]
fn a_frame_that_cannot_be_covered_ends_the_photo_and_draws_nothing_over_it() {
    let start = Instant::now();
    let mut hold = shown(start);
    assert_eq!(hold.lost("another size").map(|failure| failure.id), Some(7));
    assert_eq!(step(&mut hold, start), Step::Nothing);
    assert_eq!(camera(&mut hold, start), None);
}
