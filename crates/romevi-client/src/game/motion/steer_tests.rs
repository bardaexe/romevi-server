// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_session::{Action, Combat};

const FRAME: Duration = Duration::from_millis(50);
const EAST: f32 = -std::f32::consts::FRAC_PI_2;

fn pose(x: f32, speed: f32, flags: u16) -> Transform {
    let velocity = [speed, 0.0, 0.0];
    Transform::new([x, 0.0, 0.0], EAST)
        .unwrap()
        .with_action(Action {
            velocity,
            gait: Gait::of_velocity(velocity),
            flags,
        })
        .unwrap()
}

/// A ped followed for `frames` frames, one that stays wherever it is brought: where it ends.
fn followed(from: f32, frames: u32, pose: impl Fn(u32) -> Transform) -> (f32, Vec<Step>) {
    let start = Instant::now();
    let (mut kept, mut x, mut steps) = (None, from, Vec::new());
    for n in 0..frames {
        let at = ([x, 0.0, 0.0], Some(EAST));
        let step = follow(at, &pose(n), &mut kept, false, start + FRAME * n);
        x = step.place.map_or(x, |place| place[0]);
        steps.push(step);
    }
    (x, steps)
}

#[test]
fn a_running_player_is_followed_step_by_step_whatever_the_walk_does() {
    // 7 m/s at 20 frames a second, a ped whose task does not move it at all.
    let (x, steps) = followed(0.0, 40, |n| pose(n as f32 * 0.35, 7.0, 0));
    assert!((x - 39.0 * 0.35).abs() < 0.03, "{x}");
    assert!(steps.iter().all(|step| !step.put));
    // Its legs are given one task, and a new one a second.
    let tasks = steps.iter().filter(|step| step.task.is_some()).count();
    assert_eq!(tasks, 2);
}

#[test]
fn a_gap_is_caught_up_at_a_bounded_speed_and_only_a_far_one_is_a_jump() {
    // Four metres behind a runner: no frame goes more than the runner and 4 m/s.
    let start = Instant::now();
    let (mut kept, mut x) = (None, 0.0f32);
    for n in 0..40u32 {
        let at = ([x, 0.0, 0.0], Some(EAST));
        let wanted = 4.0 + n as f32 * 0.25;
        let step = follow(
            at,
            &pose(wanted, 5.0, 0),
            &mut kept,
            false,
            start + FRAME * n,
        );
        let to = step.place.map_or(x, |place| place[0]);
        assert!(to - x <= 0.46, "{x} to {to}");
        x = to;
    }
    assert!((x - 13.75).abs() < 0.05, "{x}");
    // Past what is caught up: put there, and what was kept is forgotten.
    let step = follow(
        ([0.0; 3], None),
        &pose(6.5, 5.0, 0),
        &mut kept,
        false,
        start,
    );
    assert!(step.put && step.place == Some([6.5, 0.0, 0.0]) && kept.is_none());
}

#[test]
fn a_standing_ped_is_told_to_stand_once_and_left_alone() {
    let (x, steps) = followed(0.4, 60, |_| pose(0.0, 0.0, 0));
    assert!(x.abs() <= 0.02, "{x}");
    assert_eq!(steps[0].task, Some(Task::Stand));
    assert!(steps[1..].iter().all(|step| step.task.is_none()));
    // Settled: nothing at all is asked of it.
    assert!(steps[40..].iter().all(|step| *step == Step::default()));
}

#[test]
fn a_heading_that_wobbles_does_not_turn_it_and_a_turn_goes_the_short_way() {
    let facing = |degrees: f32| {
        Transform::new([0.0; 3], degrees.to_radians())
            .unwrap()
            .with_action(Action::default())
            .unwrap()
    };
    let start = Instant::now();
    let mut kept = None;
    let mut at = ([0.0; 3], Some(1f32.to_radians()));
    for n in 0..20u32 {
        let wobble = if n % 2 == 0 { 359.5 } else { 2.5 };
        let step = follow(at, &facing(wobble), &mut kept, false, start + FRAME * n);
        assert_eq!(step.heading, None);
    }
    // From 1 to 340 degrees: down through 0, and it ends there.
    for n in 20..60u32 {
        let step = follow(at, &facing(340.0), &mut kept, false, start + FRAME * n);
        if let Some(heading) = step.heading {
            let degrees = heading.to_degrees();
            assert!(!(2.0..339.0).contains(&degrees), "{degrees}");
            at.1 = Some(heading);
        }
    }
    let faces = at.1.unwrap().to_degrees();
    assert!((faces - 340.0).abs() < 0.6, "{faces}");
}

#[test]
fn an_act_is_brought_along_and_neither_turned_nor_given_a_task() {
    let start = Instant::now();
    let mut kept = None;
    let at = ([0.0; 3], Some(0.0));
    follow(at, &pose(0.0, 7.0, 0), &mut kept, true, start);
    let step = follow(at, &pose(0.35, 7.0, 0), &mut kept, true, start + FRAME);
    assert_eq!(step.place, Some([0.35, 0.0, 0.0]));
    assert_eq!((step.heading, step.task), (None, None));
    // After it the ped is given a task at once.
    let step = follow(at, &pose(0.4, 7.0, 0), &mut kept, false, start + FRAME * 2);
    assert!(matches!(step.task, Some(Task::Walk { .. })));
}

#[test]
fn a_task_leads_far_ahead_and_an_aiming_player_walks_while_aiming() {
    let start = Instant::now();
    let step = follow(
        ([0.0; 3], None),
        &pose(1.0, 4.0, 0),
        &mut None,
        false,
        start,
    );
    assert_eq!(
        step.task,
        Some(Task::Walk {
            to: [9.0, 0.0, 0.0],
            speed: 2.0,
            heading: EAST
        })
    );
    let aiming = |speed| {
        pose(1.0, speed, action::AIMING)
            .with_combat(Some(Combat {
                weapon: 1,
                health: 200,
                max_health: 200,
                aim: Some([5.0, 5.0, 0.0]),
            }))
            .unwrap()
    };
    for (speed, to) in [(1.0, 3.0), (0.0, 1.0)] {
        let step = follow(([0.0; 3], None), &aiming(speed), &mut None, false, start);
        assert_eq!(
            step.task,
            Some(Task::Aim {
                to: [to, 0.0, 0.0],
                at: [5.0, 5.0, 0.0]
            })
        );
    }
}
