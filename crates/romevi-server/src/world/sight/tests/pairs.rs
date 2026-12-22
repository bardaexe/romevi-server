// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::PlayerId;
use romevi_session::entity::{ENTITY_BASE, EntityId};

use super::{eye, person, scene, vehicle, wall};
use crate::world::sight::pairs::{Lens, Target};
use crate::world::sight::points::{Body, Eye};
use crate::world::sight::{Marks, Pairs, Reason, Scene, Settings, Subject};

const VIEWER: PlayerId = PlayerId::new(1);

fn player(id: u64) -> Subject {
    Subject::Player(PlayerId::new(id))
}

/// The `number`th shared entity.
fn entity(number: u64) -> Subject {
    Subject::Entity(EntityId::new(u64::from(ENTITY_BASE) + number).unwrap())
}

/// The settings without the margin and the look-ahead, to try one test at a time.
fn bare() -> Settings {
    Settings {
        margin: 0.0,
        lookahead: Duration::ZERO,
        ..Settings::default()
    }
}

/// A view's verdict of one target.
fn judge_one(
    pairs: &mut Pairs,
    (eye, target): (&Eye, Body),
    (scene, settings): (&Scene, &Settings),
    now: Instant,
) -> Reason {
    let marks = Marks::default();
    judge(
        pairs,
        eye,
        &[(player(2), target)],
        (scene, &marks, settings),
        now,
    )[0]
}

/// A view's verdicts of these targets, in order.
fn judge(
    pairs: &mut Pairs,
    eye: &Eye,
    targets: &[(Subject, Body)],
    (scene, marks, settings): (&Scene, &Marks, &Settings),
    now: Instant,
) -> Vec<Reason> {
    let targets: Vec<Target> = targets
        .iter()
        .map(|(subject, body)| Target {
            subject: *subject,
            body: *body,
            own: false,
            loud: None,
        })
        .collect();
    let lens = Lens {
        viewer: VIEWER,
        scene,
        marks,
        settings,
    };
    let reasons = pairs.judge(eye, &targets, &[], (lens, now));
    targets
        .iter()
        .map(|target| reasons[&target.subject])
        .collect()
}

#[test]
fn a_wall_between_two_players_hides_each_from_the_other() {
    let scene = scene(&[wall(10.0, (-20.0, 20.0))]);
    let settings = Settings::default();
    let now = Instant::now();
    let (a, b) = ([0.0, 0.0, 0.0], [20.0, 0.0, 0.0]);
    let seen = |from, to| {
        judge_one(
            &mut Pairs::default(),
            (&eye(from), person(to)),
            (&scene, &settings),
            now,
        )
    };
    assert_eq!(seen(a, b), Reason::Hidden);
    assert_eq!(seen(b, a), Reason::Hidden);
    // Without the wall, in the open.
    let open = super::scene(&[wall(100.0, (-20.0, 20.0))]);
    let reason = judge_one(
        &mut Pairs::default(),
        (&eye(a), person(b)),
        (&open, &settings),
        now,
    );
    assert_eq!(reason, Reason::ClearNow);
}

#[test]
fn a_door_in_the_wall_shows_through() {
    let scene = scene(&[wall(10.0, (-20.0, -0.5)), wall(10.0, (0.5, 20.0))]);
    let reason = judge_one(
        &mut Pairs::default(),
        (&eye([0.0; 3]), person([20.0, 0.0, 0.0])),
        (&scene, &bare()),
        Instant::now(),
    );
    assert_eq!(reason, Reason::ClearNow);
}

#[test]
fn the_margin_shows_a_target_the_eye_is_two_metres_short_of_seeing() {
    // The wall ends at y = 2; the straight ray crosses it at y = 1.
    let scene = scene(&[wall(10.0, (-20.0, 2.0))]);
    let target = person([20.0, 2.0, 0.0]);
    let now = Instant::now();
    let with_margin = judge_one(
        &mut Pairs::default(),
        (&eye([0.0; 3]), target),
        (&scene, &Settings::default()),
        now,
    );
    assert_eq!(with_margin, Reason::ClearAround);
    let without = judge_one(
        &mut Pairs::default(),
        (&eye([0.0; 3]), target),
        (&scene, &bare()),
        now,
    );
    assert_eq!(without, Reason::Hidden);
}

#[test]
fn the_look_ahead_shows_a_runner_and_a_fast_car_before_the_corner() {
    // The wall ends at y = 0; both come round its end at +y.
    let scene = scene(&[wall(10.0, (-20.0, 0.0))]);
    let settings = Settings {
        margin: 0.0,
        ..Settings::default()
    };
    let now = Instant::now();
    let sprint = 7.0;
    let runner = Body {
        velocity: [0.0, sprint, 0.0],
        ..person([20.0, -4.0, 0.0])
    };
    // A car at 40 m/s is seen 30 m before.
    let car = vehicle([20.0, -28.0, 0.0], [0.0, 40.0, 0.0]);
    for target in [runner, car] {
        let reason = judge_one(
            &mut Pairs::default(),
            (&eye([0.0; 3]), target),
            (&scene, &settings),
            now,
        );
        assert_eq!(reason, Reason::ClearSoon, "{target:?}");
        let standing = Body {
            velocity: [0.0; 3],
            ..target
        };
        let reason = judge_one(
            &mut Pairs::default(),
            (&eye([0.0; 3]), standing),
            (&scene, &settings),
            now,
        );
        assert_eq!(reason, Reason::Hidden, "{standing:?}");
    }
}

#[test]
fn the_hold_keeps_what_was_seen_then_lets_it_go() {
    let scene = scene(&[wall(10.0, (-20.0, 20.0))]);
    let settings = bare();
    let start = Instant::now();
    let viewer = eye([0.0; 3]);
    let mut pairs = Pairs::default();
    let at = |ms| start + Duration::from_millis(ms);
    // In the open behind the viewer, then behind the wall.
    let open = person([-20.0, 0.0, 0.0]);
    let hidden = person([20.0, 0.0, 0.0]);
    let view = |pairs: &mut Pairs, target, ms| {
        judge_one(pairs, (&viewer, target), (&scene, &settings), at(ms))
    };
    assert_eq!(view(&mut pairs, open, 0), Reason::ClearNow);
    // Not due again for two thirds of the hold: the verdict stands.
    assert_eq!(view(&mut pairs, hidden, 500), Reason::ClearNow);
    assert_eq!(view(&mut pairs, hidden, 1100), Reason::Held);
    assert_eq!(view(&mut pairs, hidden, 1600), Reason::Hidden);
}

#[test]
fn a_target_near_the_viewer_is_held_after_it_walks_behind_the_wall() {
    let scene = scene(&[wall(10.0, (-20.0, 20.0))]);
    let settings = bare();
    let start = Instant::now();
    let viewer = eye([9.0, 0.0, 0.0]);
    let mut pairs = Pairs::default();
    let at = |ms| start + Duration::from_millis(ms);
    let view = |pairs: &mut Pairs, target, ms| {
        judge_one(pairs, (&viewer, target), (&scene, &settings), at(ms))
    };
    // Within the near bubble, though behind the wall: shown without a ray.
    assert_eq!(view(&mut pairs, person([12.0, 0.0, 0.0]), 0), Reason::Near);
    // Out of it and behind the wall: held for the hold, then hidden.
    let away = person([30.0, 0.0, 0.0]);
    assert_eq!(view(&mut pairs, away, 100), Reason::Held);
    assert_eq!(view(&mut pairs, away, 1600), Reason::Hidden);
}

#[test]
fn near_and_marked_beat_cover_and_never_shown_beats_them() {
    let scene = scene(&[wall(2.5, (-20.0, 20.0))]);
    let settings = Settings::default();
    let now = Instant::now();
    let viewer = eye([0.0; 3]);
    let near = person([5.0, 0.0, 0.0]);
    let far = person([20.0, 0.0, 0.0]);
    let mut marks = Marks::default();
    let targets = [(player(2), near), (player(3), far), (player(4), far)];
    let reasons = judge(
        &mut Pairs::default(),
        &viewer,
        &targets,
        (&scene, &marks, &settings),
        now,
    );
    assert_eq!(reasons, [Reason::Near, Reason::Hidden, Reason::Hidden]);
    assert!(marks.set_always(player(3), "race", true));
    assert!(marks.set_shown_to((VIEWER, player(2)), "race", Some(false)));
    let reasons = judge(
        &mut Pairs::default(),
        &viewer,
        &targets,
        (&scene, &marks, &settings),
        now,
    );
    assert_eq!(reasons, [Reason::Never, Reason::Marked, Reason::Hidden]);
    assert!(marks.set_sees_all(VIEWER, "admin", true));
    let reasons = judge(
        &mut Pairs::default(),
        &viewer,
        &targets,
        (&scene, &marks, &settings),
        now,
    );
    assert_eq!(reasons, [Reason::Never, Reason::Marked, Reason::Marked]);
    // The resources let go when they stop.
    assert!(marks.stopped("race"));
    assert!(marks.stopped("admin"));
    assert!(marks.is_empty());
}

#[test]
fn a_hidden_subject_is_shown_only_by_name_and_to_who_sees_all() {
    use crate::world::sight::marks::{MAX_MARKS, Mark};
    let two = player(2);
    let mut marks = Marks::default();
    assert!(!marks.hides());
    assert!(marks.set_hidden(two, "admin", true));
    assert!(marks.set_hidden(two, "event", true));
    assert!(marks.hidden(two) && marks.hides());
    assert_eq!(marks.of(VIEWER, two), Mark::Never);
    // Always shown does not show it; seeing all does, and so does its name.
    assert!(marks.set_always(two, "flag", true));
    assert_eq!(marks.of(VIEWER, two), Mark::Never);
    assert!(marks.set_sees_all(VIEWER, "admin", true));
    assert_eq!(marks.of(VIEWER, two), Mark::Shown);
    assert!(marks.set_shown_to((VIEWER, two), "roles", Some(false)));
    assert_eq!(marks.of(VIEWER, two), Mark::Never);
    assert!(marks.set_sees_all(VIEWER, "admin", false));
    assert!(marks.set_shown_to((VIEWER, two), "roles", Some(true)));
    assert_eq!(marks.of(VIEWER, two), Mark::Shown);
    assert!(marks.set_shown_to((VIEWER, two), "roles", None));
    // Every resource that hid it must let go, or stop.
    assert!(marks.set_hidden(two, "admin", false));
    assert_eq!(marks.of(VIEWER, two), Mark::Never);
    assert!(marks.stopped("event"));
    assert!(!marks.hidden(two) && !marks.hides());
    assert_eq!(marks.of(VIEWER, two), Mark::Shown);
    // A player who leaves, and an entity that goes, take theirs along.
    assert!(marks.set_hidden(two, "admin", true));
    marks.left(PlayerId::new(2));
    assert!(marks.set_hidden(entity(7), "admin", true));
    assert_eq!(marks.entities().count(), 1);
    marks.forget(entity(7));
    assert!(marks.is_empty());
    // The limit counts what is hidden, not how many hide it.
    for id in 0..MAX_MARKS as u64 {
        assert!(marks.set_hidden(player(id + 1), "admin", true));
    }
    assert!(marks.set_hidden(two, "event", true));
    assert!(!marks.set_hidden(player(MAX_MARKS as u64 + 1), "admin", true));
}

#[test]
fn what_the_viewer_owns_is_shown_and_riders_follow_their_vehicle() {
    let scene = scene(&[wall(10.0, (-20.0, 20.0))]);
    let settings = Settings::default();
    let mut marks = Marks::default();
    // Never shown, but the viewer's own: shown.
    assert!(marks.set_shown_to((VIEWER, entity(7)), "race", Some(false)));
    let car = vehicle([20.0, 0.0, 0.0], [0.0; 3]);
    let targets = [
        Target {
            subject: entity(7),
            body: car,
            own: true,
            loud: None,
        },
        Target {
            subject: entity(8),
            body: car,
            own: false,
            loud: None,
        },
        Target {
            subject: player(2),
            body: person([20.0, 0.0, 0.0]),
            own: false,
            loud: None,
        },
    ];
    let lens = Lens {
        viewer: VIEWER,
        scene: &scene,
        marks: &marks,
        settings: &settings,
    };
    let mut pairs = Pairs::default();
    // Player 2 sits in the viewer's own car 7.
    let reasons = pairs.judge(
        &eye([0.0; 3]),
        &targets,
        &[(player(2), entity(7))],
        (lens, Instant::now()),
    );
    assert_eq!(reasons[&entity(7)], Reason::Own);
    assert_eq!(reasons[&player(2)], Reason::Coupled);
    assert_eq!(reasons[&entity(8)], Reason::Hidden);
}

#[test]
fn the_budget_is_never_passed_and_a_pair_it_did_not_reach_is_shown() {
    let scene = scene(&[wall(10.0, (-100.0, 100.0))]);
    let settings = Settings {
        rays: 100,
        ..Settings::default()
    };
    let marks = Marks::default();
    let targets: Vec<(Subject, Body)> = (0..50)
        .map(|index| (player(10 + index), person([20.0, index as f32, 0.0])))
        .collect();
    let mut pairs = Pairs::default();
    let start = Instant::now();
    let mut overdue = 0;
    for step in 0..10 {
        let now = start + Duration::from_millis(50 * step);
        let reasons = judge(
            &mut pairs,
            &eye([0.0; 3]),
            &targets,
            (&scene, &marks, &settings),
            now,
        );
        assert!(pairs.spent().rays <= settings.rays, "step {step}");
        overdue += reasons.iter().filter(|r| **r == Reason::Overdue).count();
        // Nothing is hidden that was not judged: every reason is hidden or shown on doubt.
        assert!(
            reasons
                .iter()
                .all(|r| matches!(r, Reason::Hidden | Reason::Overdue))
        );
    }
    assert!(pairs.spent().capped || overdue == 0);
    assert!(overdue > 0, "50 pairs of 30 rays each do not fit 100 rays");
}

#[test]
fn a_still_pair_costs_no_ray_until_the_scene_changes() {
    let wall = wall(10.0, (-20.0, 20.0));
    let first = scene(&[wall]);
    let settings = Settings::default();
    let marks = Marks::default();
    let targets = [(player(2), person([20.0, 0.0, 0.0]))];
    let mut pairs = Pairs::default();
    let start = Instant::now();
    let viewer = eye([0.0; 3]);
    let lens = (&first, &marks, &settings);
    judge(&mut pairs, &viewer, &targets, lens, start);
    assert!(pairs.spent().rays > 0);
    // Due again after a third of the look-ahead; nothing moved: no ray.
    let later = start + settings.lookahead;
    assert_eq!(
        judge(&mut pairs, &viewer, &targets, lens, later),
        [Reason::Hidden]
    );
    assert_eq!(pairs.spent().rays, 0);
    // The same boxes in a new scene: judged again.
    let mut occluders = crate::world::sight::Occluders::default();
    occluders.name("wall", wall).unwrap();
    let second = Scene::of(&occluders, 2);
    let again = later + settings.lookahead;
    judge(
        &mut pairs,
        &viewer,
        &targets,
        (&second, &marks, &settings),
        again,
    );
    assert!(pairs.spent().rays > 0);
}

#[test]
fn a_loud_target_behind_the_wall_is_shown_within_its_range_and_not_beyond() {
    use crate::world::sight::loud::{ENGINE_RANGE, SHOT_RANGE};
    let scene = scene(&[wall(10.0, (-200.0, 200.0))]);
    let settings = bare();
    let marks = Marks::default();
    let lens = Lens {
        viewer: VIEWER,
        scene: &scene,
        marks: &marks,
        settings: &settings,
    };
    let loud = |subject, x: f32, range| Target {
        subject,
        body: person([x, 0.0, 0.0]),
        own: false,
        loud: range,
    };
    let targets = [
        loud(player(2), 200.0, Some(SHOT_RANGE)),
        loud(player(3), 300.0, Some(SHOT_RANGE)),
        loud(entity(7), 60.0, Some(ENGINE_RANGE)),
        loud(entity(8), 80.0, Some(ENGINE_RANGE)),
        loud(player(4), 20.0, None),
    ];
    let reasons = Pairs::default()
        .judge(&eye([0.0; 3]), &targets, &[], (lens, Instant::now()))
        .clone();
    assert_eq!(reasons[&player(2)], Reason::Loud);
    assert_eq!(
        reasons[&player(3)],
        Reason::Hidden,
        "beyond the shot's range"
    );
    assert_eq!(reasons[&entity(7)], Reason::Loud);
    assert_eq!(
        reasons[&entity(8)],
        Reason::Hidden,
        "beyond the engine's range"
    );
    assert_eq!(reasons[&player(4)], Reason::Hidden, "quiet");
}
