// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_session::sky::{Over, Stage};

use super::*;

const PLACE: [f32; 3] = [100.0, 200.0, 5.0];

fn over(at: Option<[f32; 3]>) -> Over {
    Over {
        at,
        height: 400.0,
        angle: 90.0,
        heading: 0.0,
        ms: 3000,
    }
}

fn told(serial: u32, screen: bool, camera: Stage) -> Told {
    Told {
        serial,
        screen,
        camera,
    }
}

/// One player whose game answered at once, behind the loading screen of their join.
fn joined(now: Instant) -> Skies {
    let mut skies = Skies::default();
    skies.joined(1, now);
    skies.supported(1, true);
    skies.heard(1, told(0, true, Stage::Rising));
    skies.take();
    skies
}

fn last_wish(out: &Out) -> Wish {
    out.wishes.last().expect("a wish").1.clone()
}

#[test]
fn nothing_is_sent_while_no_resource_asks() {
    let now = Instant::now();
    let mut skies = Skies::default();
    skies.joined(1, now);
    skies.supported(1, true);
    skies.spawned(1, now);
    skies.maintain(|_| true, now + HOLD * 2);
    assert_eq!(skies.take(), Out::default());
}

#[test]
fn the_screen_and_the_camera_are_held_apart() {
    let now = Instant::now();
    let mut skies = joined(now);
    let gone = skies.hide(1, "select", now + HOLD).unwrap();
    let up = skies.rise((1, "tour"), over(None), now + HOLD).unwrap();
    let out = skies.take();
    let wish = last_wish(&out);
    assert_eq!(wish.screen, Some(false));
    assert!(matches!(wish.camera, Camera::Up(_)));
    assert_eq!(out.bodies, [(1, Body::Above(None))]);
    // Each refuses the other's part.
    assert_eq!(
        skies.show((1, "tour"), None, now + HOLD),
        Err(Refused::NotYours)
    );
    assert_eq!(
        skies.move_to((1, "select"), |over| over),
        Err(Refused::NotYours)
    );
    skies.heard(1, told(wish.serial, false, Stage::Up));
    let out = skies.take();
    assert_eq!(out.settled, [(gone, None), (up, None)]);
    assert_eq!(out.heard, [(1, Heard::Hidden), (1, Heard::Up)]);
    // The screen is gone: nobody holds it any more.
    assert_eq!(last_wish(&out).screen, None);
    assert!(skies.show((1, "tour"), None, now + HOLD).is_ok());
}

#[test]
fn an_older_word_of_the_game_answers_nothing() {
    let now = Instant::now();
    let mut skies = joined(now);
    skies.rise((1, "a"), over(None), now + HOLD).unwrap();
    let first = last_wish(&skies.take());
    let there = skies
        .move_to((1, "a"), |from| Over {
            at: Some(PLACE),
            ..from
        })
        .unwrap();
    let second = last_wish(&skies.take());
    skies.heard(1, told(first.serial, true, Stage::Up));
    assert!(skies.take().settled.is_empty(), "above the first place");
    skies.heard(1, told(second.serial, true, Stage::Up));
    assert_eq!(skies.take().settled, [(there, None)]);
}

#[test]
fn a_spawn_brings_the_camera_down_and_the_body_back() {
    let now = Instant::now();
    let mut skies = joined(now);
    skies.rise((1, "a"), over(Some(PLACE)), now + HOLD).unwrap();
    assert_eq!(
        skies.land((1, "a"), (None, DOWN_MS), (false, now)),
        Err(Refused::NotSpawned)
    );
    skies.spawned(1, now);
    let out = skies.take();
    let wish = last_wish(&out);
    assert!(matches!(wish.camera, Camera::Down { at: None, .. }));
    skies.heard(1, told(wish.serial, false, Stage::Landing));
    assert!(skies.take().bodies.is_empty());
    skies.heard(1, told(wish.serial, false, Stage::Down));
    let out = skies.take();
    assert_eq!(out.bodies, [(1, Body::Back)]);
    assert_eq!(out.heard, [(1, Heard::Landed)]);
    assert_eq!(last_wish(&out).camera, Camera::Auto);
}

#[test]
fn a_hold_ends_with_its_time_and_with_its_resource() {
    let now = Instant::now();
    let mut skies = joined(now);
    let limit = Duration::from_secs(5);
    let up = skies.rise((1, "a"), over(None), now + limit).unwrap();
    skies
        .show((1, "b"), Some("Hold on".into()), now + HOLD)
        .unwrap();
    skies.take();
    skies.maintain(|_| true, now + limit);
    let out = skies.take();
    assert_eq!(out.settled, [(up, Some(Refused::Limit))]);
    assert!(matches!(last_wish(&out).camera, Camera::Down { .. }));
    assert_eq!(out.lines.len(), 1);
    skies.stopped("b", |_| true, now + limit);
    let wish = last_wish(&skies.take());
    assert_eq!((wish.screen, wish.text), (None, None));
    // A game that never says it is down is not waited for.
    skies.maintain(|_| true, now + limit + DOWN_WITHIN);
    let out = skies.take();
    assert_eq!(out.bodies, [(1, Body::Back)]);
    assert_eq!(last_wish(&out).camera, Camera::Auto);
}

#[test]
fn a_camera_let_go_before_the_spawn_waits_above() {
    let now = Instant::now();
    let mut skies = joined(now);
    skies.rise((1, "a"), over(None), now + HOLD).unwrap();
    skies.take();
    skies.stopped("a", |_| false, now);
    assert_eq!(last_wish(&skies.take()).camera, Camera::Auto);
}

#[test]
fn an_older_game_is_told_nothing_and_its_calls_end() {
    let now = Instant::now();
    let mut skies = Skies::default();
    skies.joined(1, now);
    let gone = skies.hide(1, "a", now + HOLD).unwrap();
    let up = skies.rise((1, "a"), over(None), now + HOLD).unwrap();
    assert!(skies.take().wishes.is_empty());
    skies.maintain(|_| false, now + ANSWER_WITHIN);
    let out = skies.take();
    let why = Some(Refused::Unsupported);
    assert_eq!(out.settled, [(gone, why), (up, why)]);
    assert_eq!(out.bodies, [(1, Body::Back)]);
    assert!(out.wishes.is_empty());
    assert_eq!(skies.hide(1, "a", now + HOLD), Err(Refused::Unsupported));
}

#[test]
fn a_player_who_left_ends_what_waited() {
    let now = Instant::now();
    let mut skies = joined(now);
    let up = skies.rise((1, "a"), over(None), now + HOLD).unwrap();
    skies.left(1);
    let out = skies.take();
    assert_eq!(out.settled, [(up, Some(Refused::Gone))]);
    assert_eq!(out.bodies, [(1, Body::Above(None)), (1, Body::Back)]);
    assert_eq!(skies.hide(1, "a", now), Err(Refused::Gone));
}

#[test]
fn a_line_goes_with_the_screen() {
    let now = Instant::now();
    let mut skies = joined(now);
    skies.set_text(1, "a", Some("Data".into())).unwrap();
    assert_eq!(last_wish(&skies.take()).text.as_deref(), Some("Data"));
    assert_eq!(skies.set_text(1, "b", None), Err(Refused::NotYours));
    skies.heard(1, told(1, false, Stage::Landing));
    assert_eq!(
        skies.set_text(1, "b", Some("Late".into())),
        Err(Refused::NotShown)
    );
}
