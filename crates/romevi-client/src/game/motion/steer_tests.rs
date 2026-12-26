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

#[test]
fn a_stride_that_runs_on_after_a_stop_does_not_carry_the_ped_off() {
    // Its player stood still at once out of a sprint; the ped's own legs go on for a second.
    let start = Instant::now();
    let (mut kept, mut x) = (None, 0.0f32);
    for n in 0..40u32 {
        let at = ([x, 0.0, 0.0], Some(EAST));
        let step = follow(at, &pose(0.0, 0.0, 0), &mut kept, false, start + FRAME * n);
        x = step.place.map_or(x, |place| place[0]);
        // One frame of its stride, which slows from 7 m/s.
        let stride = (7.0 - n as f32 * 0.35).max(0.0) * FRAME.as_secs_f32();
        x += stride;
        assert!(x <= stride * 2.0 + 0.03, "{x} in frame {n}");
    }
    assert!(x <= 0.03, "{x}");
}

#[test]
fn a_ped_on_its_feet_keeps_the_height_the_game_gives_it() {
    // The ground is 2 cm above where its player's game had it.
    let start = Instant::now();
    let mut kept = None;
    for n in 0..20u32 {
        let at = ([n as f32 * 0.35 - 0.1, 0.0, 0.02], Some(EAST));
        let wanted = pose(n as f32 * 0.35, 7.0, 0);
        let step = follow(at, &wanted, &mut kept, false, start + FRAME * n);
        assert!(step.place.is_none_or(|place| place[2] == 0.02), "{step:?}");
    }
    // A step off, in the air, or in an act: its player's height.
    for (height, flags, acting) in [
        (0.5, 0, false),
        (0.1, action::IN_AIR, false),
        (0.1, 0, true),
    ] {
        let at = ([7.0, 0.0, height], Some(EAST));
        kept = None;
        follow(at, &pose(7.0, 7.0, flags), &mut kept, acting, start);
        let next = pose(7.35, 7.0, flags);
        let step = follow(at, &next, &mut kept, acting, start + FRAME);
        assert!(step.place.unwrap()[2] < height, "{height} {flags} {acting}");
    }
}

#[test]
fn a_ped_brought_up_a_hill_rises_with_it() {
    let start = Instant::now();
    let climbing = |x: f32| {
        let velocity = [4.0, 0.0, 1.0];
        Transform::new([x, 0.0, x / 4.0], EAST)
            .unwrap()
            .with_action(Action {
                velocity,
                gait: Gait::of_velocity(velocity),
                flags: 0,
            })
            .unwrap()
    };
    let mut kept = None;
    follow(
        ([0.0; 3], Some(EAST)),
        &climbing(0.0),
        &mut kept,
        false,
        start,
    );
    let at = ([0.0; 3], Some(EAST));
    let step = follow(at, &climbing(0.2), &mut kept, false, start + FRAME);
    let [x, _, z] = step.place.unwrap();
    assert!((x - 0.2).abs() < 1e-5 && (z - 0.05).abs() < 1e-5);
}

#[test]
fn a_ped_left_in_the_air_behind_a_step_comes_down_and_a_steady_difference_is_left() {
    // Walked over a step 30 cm down; writing its height each frame keeps it from falling.
    let start = Instant::now();
    let run = |step_down: f32, frames: u32| {
        let (mut kept, mut z, mut x) = (None, 0.0f32, 0.0f32);
        let mut turns = 0;
        for n in 0..frames {
            let ground = if n < 20 { 0.0 } else { -step_down };
            let velocity = [1.4, 0.0, 0.0];
            let wanted = Transform::new([n as f32 * 0.07 + 0.05, 0.0, ground], EAST)
                .unwrap()
                .with_action(Action {
                    velocity,
                    gait: Gait::Walk,
                    flags: 0,
                })
                .unwrap();
            let at = ([x, 0.0, z], Some(EAST));
            let step = follow(at, &wanted, &mut kept, false, start + FRAME * n);
            let to = step.place.map_or(z, |place| place[2]);
            turns += u32::from((to - z).abs() > 0.004);
            (x, z) = (step.place.map_or(x, |place| place[0]), to);
        }
        (z + step_down, turns)
    };
    let (over, _) = run(0.3, 60);
    assert!(over < 0.1, "{over}");
    // 3 cm, as two games' ground differ: not touched at all.
    assert_eq!(run(0.03, 60).1, 0);
}

#[test]
fn a_standing_ped_hung_in_the_air_is_brought_down() {
    // Seen at the foot of stairs: in the right place, 27 cm over the ground, and it stayed there.
    let start = Instant::now();
    let pose = Transform::new([0.0; 3], EAST).unwrap();
    let (mut kept, mut z) = (None, 0.27f32);
    for n in 0..60 {
        let at = ([0.0, 0.0, z], Some(EAST));
        let step = follow(at, &pose, &mut kept, false, start + FRAME * n);
        z = step.place.map_or(z, |place| place[2]);
    }
    assert!(z < 0.1, "{z}");
}

/// How often a ped is stopped outright in the 2 s after its player stopped, going by itself
/// `speed` metres a second at a time since then.
fn halts(speed: impl Fn(f32) -> f32) -> usize {
    let start = Instant::now();
    let pose = Transform::new([0.0; 3], EAST).unwrap();
    let frame = Duration::from_millis(30);
    let (mut kept, mut x, mut since) = (None, 0.0f32, 0u32);
    (0..66u32)
        .filter(|n| {
            let at = ([x, 0.0, 0.0], Some(EAST));
            let step = follow(at, &pose, &mut kept, false, start + frame * *n);
            let halted = step.task == Some(Task::Halt);
            since = if halted { 1000 } else { since + 1 };
            let own = if since < 1000 {
                speed(frame.as_secs_f32() * since as f32)
            } else {
                0.0
            };
            x = step.place.map_or(x, |place| place[0]) + own * frame.as_secs_f32();
            halted
        })
        .count()
}

#[test]
fn a_ped_that_does_not_slow_down_when_told_to_stand_is_stopped_outright() {
    // As measured in the game: from 3.9 to 10 m/s, and from a walk to 5.
    assert_eq!(halts(|t| (3.9 + 3.5 * t).min(10.0)), 1);
    assert_eq!(halts(|t| 0.5 + 3.0 * t), 1);
    // One that runs on as it was, and one that walks on the spot.
    assert_eq!(halts(|_| 7.0), 1);
    assert_eq!(halts(|_| 2.9), 1);
    assert_eq!(halts(|_| 1.5), 1);
    // A metre at once in every sixth frame.
    let leaps = |t: f32| {
        if (t / 0.03).round() as u32 % 6 == 5 {
            33.0
        } else {
            0.0
        }
    };
    assert_eq!(halts(leaps), 1);
    // A stop after a sprint, one that wavers, and one at rest.
    assert_eq!(halts(|t| (6.6 - 5.0 * t).max(0.0)), 0);
    let wavers = |t: f32| (2.9 - 1.9 * t).max(0.0) * (1.0 + (t * 40.0).sin() * 0.3);
    assert_eq!(halts(wavers), 0);
    assert_eq!(halts(|_| 0.0), 0);
}
