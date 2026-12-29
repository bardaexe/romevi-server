// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::{Action, Combat, Gait, Transform, action};

use super::acts::*;

/// A pistol's key, as a player's sample may name one.
const WEAPON: u32 = 0x1B06_D571;

fn pose(gait: Gait, flags: u16, aim: Option<[f32; 3]>) -> Transform {
    Transform::new([0.0; 3], 0.0)
        .unwrap()
        .with_action(Action {
            velocity: [0.0; 3],
            gait,
            flags,
        })
        .unwrap()
        .with_combat(Some(Combat {
            weapon: WEAPON,
            health: 200,
            max_health: 200,
            aim,
        }))
        .unwrap()
}

/// Every weapon is a gun, for the tests that are not about which ones are.
fn any_gun(_: u32) -> bool {
    true
}

fn still(flags: u16) -> Transform {
    pose(Gait::Still, flags, None)
}

/// The acts of `poses`, one frame each, `apart` from each other, with plenty of shots a frame.
fn frames(poses: &[Transform], apart: Duration) -> Vec<Vec<Act>> {
    let free: Vec<(Transform, bool)> = poses.iter().map(|pose| (*pose, false)).collect();
    frames_of(&mut Acting::default(), &free, apart)
}

/// The acts of `poses` (each with whether the stand-in's body is busy that frame), one frame
/// each, `apart` from each other, with plenty of shots a frame; `acting` kept.
fn frames_of(acting: &mut Acting, poses: &[(Transform, bool)], apart: Duration) -> Vec<Vec<Act>> {
    let start = Instant::now();
    poses
        .iter()
        .enumerate()
        .map(|(frame, (pose, busy))| {
            let mut shots = SHOTS_PER_FRAME;
            decide(
                acting,
                pose,
                start + apart * frame as u32,
                *busy,
                &mut shots,
                &mut any_gun,
            )
        })
        .collect()
}

#[test]
fn jumps_and_climbs_start_on_the_rising_edge_only() {
    let frame = Duration::from_millis(16);
    let acts = frames(
        &[
            still(0),
            still(action::JUMPING),
            still(action::JUMPING),
            still(0),
            still(action::CLIMBING | action::JUMPING),
        ],
        frame,
    );
    assert_eq!(acts[1], vec![Act::Jump]);
    assert!(acts[2].is_empty(), "not again while the flag stays on");
    assert!(acts[3].is_empty());
    assert_eq!(acts[4], vec![Act::Climb], "a climb, not a jump as well");
}

#[test]
fn an_act_holds_the_walk_until_it_has_played() {
    let start = Instant::now();
    let mut acting = Acting::default();
    let mut shots = SHOTS_PER_FRAME;
    let jumping = still(action::JUMPING);
    decide(
        &mut acting,
        &jumping,
        start,
        false,
        &mut shots,
        &mut any_gun,
    );
    assert!(held(&acting, &jumping, start + JUMP_HOLD / 2));
    let landed = still(0);
    assert!(!held(&acting, &landed, start + JUMP_HOLD));
    // Down or climbing holds it for as long as the flag is on; a dead player's does not.
    assert!(held(&Acting::default(), &still(action::RAGDOLL), start));
    assert!(held(&Acting::default(), &still(action::CLIMBING), start));
    assert!(!held(
        &Acting::default(),
        &still(action::RAGDOLL | action::DEAD),
        start
    ));
}

#[test]
fn shots_are_drawn_at_a_limited_rate_and_only_with_a_weapon() {
    let firing = pose(Gait::Still, action::SHOOTING, Some([10.0, 0.0, 1.0]));
    // Every 50 ms while the flag stays on: one shot each SHOT_EVERY.
    let acts = frames(&[firing, firing, firing, firing], SHOT_EVERY / 2);
    let shots: Vec<bool> = acts
        .iter()
        .map(|acts| acts.iter().any(|act| matches!(act, Act::Shoot { .. })))
        .collect();
    assert_eq!(shots, [true, false, true, false]);
    assert_eq!(
        acts[0],
        vec![Act::Shoot {
            aim: Some([10.0, 0.0, 1.0]),
            first: true,
            seated: false
        }]
    );
    assert_eq!(
        acts[2],
        vec![Act::Shoot {
            aim: Some([10.0, 0.0, 1.0]),
            first: false,
            seated: false
        }],
        "the same burst"
    );
    // No shot left this frame: none drawn.
    let mut none_left = 0;
    assert!(
        decide(
            &mut Acting::default(),
            &firing,
            Instant::now(),
            false,
            &mut none_left,
            &mut any_gun
        )
        .is_empty()
    );
    // No weapon known: none drawn.
    let unarmed = firing
        .with_combat(Some(Combat {
            weapon: 0,
            health: 200,
            max_health: 200,
            aim: None,
        }))
        .unwrap();
    assert!(frames(&[unarmed], SHOT_EVERY)[0].is_empty());
}

#[test]
fn only_a_gun_s_shots_are_drawn() {
    let firing = pose(Gait::Still, action::SHOOTING, Some([10.0, 0.0, 1.0]));
    let mut asked = Vec::new();
    let mut no_gun = |weapon: u32| {
        asked.push(weapon);
        false
    };
    let mut acting = Acting::default();
    let mut shots = SHOTS_PER_FRAME;
    assert!(
        decide(
            &mut acting,
            &firing,
            Instant::now(),
            false,
            &mut shots,
            &mut no_gun
        )
        .is_empty()
    );
    assert_eq!(asked, [WEAPON], "the player's weapon is asked about");
    assert_eq!(shots, SHOTS_PER_FRAME, "no shot of the frame's is taken");
    assert_eq!(acting.shot_at, None);
    // Not shooting: the weapon is not asked about.
    let mut not_asked = |_: u32| panic!("asked without a shot");
    let standing = still(0);
    assert!(
        decide(
            &mut acting,
            &standing,
            Instant::now(),
            false,
            &mut shots,
            &mut not_asked
        )
        .is_empty()
    );
}

#[test]
fn a_frame_draws_at_most_its_share_of_shots() {
    let firing = still(action::SHOOTING);
    let mut shots = SHOTS_PER_FRAME;
    let now = Instant::now();
    let drawn = (0..SHOTS_PER_FRAME + 2)
        .filter(|_| {
            !decide(
                &mut Acting::default(),
                &firing,
                now,
                false,
                &mut shots,
                &mut any_gun,
            )
            .is_empty()
        })
        .count();
    assert_eq!(drawn, SHOTS_PER_FRAME);
}

#[test]
fn a_player_down_falls_limp_does_nothing_else_and_gets_up() {
    let down = still(action::RAGDOLL | action::SHOOTING | action::JUMPING);
    let acts = frames(&[still(0), down, down, still(0)], SHOT_EVERY);
    assert_eq!(acts[1], vec![Act::FallLimp]);
    assert!(acts[2].is_empty());
    assert_eq!(acts[3], vec![Act::GetUp]);
}

#[test]
fn reloads_swings_and_crouches_follow_their_flags() {
    let frame = Duration::from_millis(16);
    let acts = frames(
        &[
            still(action::RELOADING),
            pose(Gait::Run, action::RELOADING | action::MELEE, None),
        ],
        frame,
    );
    assert_eq!(acts[0], vec![Act::Reload { standing: true }]);
    assert_eq!(acts[1], vec![Act::Swing]);
    let acts = frames(&[pose(Gait::Run, action::RELOADING, None)], frame);
    assert_eq!(acts[0], vec![Act::Reload { standing: false }]);
    // A swing again soon after is not shown twice.
    let acts = frames(
        &[still(action::MELEE), still(0), still(action::MELEE)],
        SWING_EVERY / 4,
    );
    assert_eq!(acts[0], vec![Act::Swing]);
    assert!(acts[2].is_empty());
    // Crouched standing still: a crouch, given again every DUCK_EVERY.
    let crouched = still(action::CROUCHING);
    let acts = frames(&[crouched, crouched, crouched], DUCK_EVERY / 2);
    assert_eq!(acts[0], vec![Act::Duck]);
    assert!(acts[1].is_empty());
    assert_eq!(acts[2], vec![Act::Duck]);
    // Crouched on the move or aiming: walked as usual.
    assert!(!crouched_still(action::CROUCHING, Gait::Walk));
    assert!(!crouched_still(
        action::CROUCHING | action::AIMING,
        Gait::Still
    ));
    // Dead: nothing; in a vehicle: none of these (its shots: below).
    assert!(frames(&[still(action::DEAD | action::JUMPING)], frame)[0].is_empty());
    let seated = action::IN_VEHICLE | action::JUMPING | action::RELOADING | action::CROUCHING;
    assert!(frames(&[still(seated)], frame)[0].is_empty());
}

#[test]
fn a_drawn_shot_leaves_ahead_of_the_stand_in_toward_its_end() {
    // Heading 0 faces north (+y); with no aim the shot goes straight ahead.
    let end = shot_end([0.0; 3], 0.0, None);
    assert!(end[0].abs() < 1e-4 && (end[1] - STRAIGHT_AHEAD_REACH).abs() < 1e-3);
    assert_eq!(
        shot_end([0.0; 3], 0.0, Some([3.0, 4.0, 5.0])),
        [3.0, 4.0, 5.0]
    );
    let from = muzzle([0.0; 3], 0.0, [10.0, 0.0, 0.0]);
    assert_eq!(from, [MUZZLE_AHEAD, 0.0, MUZZLE_HEIGHT]);
    // An end straight above: ahead along the heading.
    let up = muzzle([0.0; 3], 0.0, [0.0, 0.0, 10.0]);
    assert!(up[0].abs() < 1e-6 && (up[1] - MUZZLE_AHEAD).abs() < 1e-6);
}

#[test]
fn a_drawn_shot_stops_short_of_the_local_player() {
    let (from, to) = ([0.0, 0.0, 1.0], [20.0, 0.0, 1.0]);
    // Far from the line: drawn whole.
    assert_eq!(spare(from, to, Some([10.0, 5.0, 1.0])), Some(to));
    assert_eq!(spare(from, to, None), Some(to));
    // Behind the shooter: drawn whole.
    assert_eq!(spare(from, to, Some([-3.0, 0.0, 1.0])), Some(to));
    // On the line, 10 m out: it ends PLAYER_CLEARANCE before.
    let cut = spare(from, to, Some([10.0, 0.5, 1.0])).unwrap();
    assert!((cut[0] - (10.0 - PLAYER_CLEARANCE)).abs() < 1e-4);
    // Right in front of the shooter: nothing is drawn.
    assert_eq!(spare(from, to, Some([1.0, 0.0, 1.0])), None);
    // Too short to draw.
    assert_eq!(spare(from, [0.5, 0.0, 1.0], None), None);
}

#[test]
fn a_swing_reaches_the_nearest_in_reach_but_itself() {
    let targets = [
        (1, [0.0, 0.0, 0.0]),
        (2, [1.5, 0.0, 0.0]),
        (3, [1.0, 0.0, 0.0]),
    ];
    assert_eq!(nearest_within([0.0; 3], 1, &targets, 2.0), Some(3));
    assert_eq!(nearest_within([0.0; 3], 1, &targets, 0.5), None);
    assert_eq!(nearest_within([0.0; 3], 1, &[], 2.0), None);
}

#[test]
fn a_seated_shooter_draws_only_its_shots_at_the_limited_rate() {
    let aim = Some([10.0, 0.0, 1.0]);
    let seated = action::IN_VEHICLE | action::SHOOTING | action::AIMING;
    // Reloading, in melee and crouched as well: only the shots are drawn, one each SHOT_EVERY.
    let busy = seated | action::RELOADING | action::MELEE | action::CROUCHING;
    let firing = pose(Gait::Still, busy, aim);
    let acts = frames(&[firing, firing, firing], SHOT_EVERY / 2);
    let shot = |first| Act::Shoot {
        aim,
        first,
        seated: true,
    };
    assert_eq!(acts, [vec![shot(true)], vec![], vec![shot(false)]]);
    // Its player not shooting: nothing; a dead one: nothing either.
    assert!(frames(&[pose(Gait::Still, action::IN_VEHICLE, aim)], SHOT_EVERY)[0].is_empty());
    let dead = pose(Gait::Still, seated | action::DEAD, aim);
    assert!(frames(&[dead], SHOT_EVERY)[0].is_empty());
    // Not its walk to hold.
    assert!(!held(&Acting::default(), &firing, Instant::now()));
}

#[test]
fn a_seated_shot_leaves_outside_the_car_and_spares_the_local_player() {
    let at = [0.0, 0.0, 1.0];
    let from = seat_muzzle(at, [0.0, 10.0, 1.0]);
    assert!(from[0].abs() < 1e-6 && (from[1] - SEAT_MUZZLE_AHEAD).abs() < 1e-6);
    // Toward a target above: along the line, in three dimensions.
    let up = seat_muzzle(at, [0.0, 0.0, 11.0]);
    assert!((up[2] - (1.0 + SEAT_MUZZLE_AHEAD)).abs() < 1e-6);
    // A target at the stand-in's own place: a finite point, and no shot drawn from it.
    let own = seat_muzzle(at, at);
    assert!(own.iter().all(|value| value.is_finite()));
    assert_eq!(spare(own, at, None), None);
    // Aimed past the local player (on the line, in the same car's next seat): cut short or
    // not drawn at all.
    let end = [0.0, 30.0, 1.0];
    let from = seat_muzzle(at, end);
    let cut = spare(from, end, Some([0.0, 10.0, 1.0])).unwrap();
    assert!((cut[1] - (10.0 - PLAYER_CLEARANCE)).abs() < 1e-4);
    assert_eq!(spare(from, end, Some([0.0, 2.5, 1.0])), None);
}

#[test]
fn a_busy_body_is_given_no_jump_climb_swing_reload_or_crouch() {
    let frame = Duration::from_millis(16);
    for flag in [
        action::JUMPING,
        action::CLIMBING,
        action::MELEE,
        action::RELOADING,
        action::CROUCHING,
    ] {
        let mut acting = Acting::default();
        let acts = frames_of(
            &mut acting,
            &[(still(0), false), (still(flag), true), (still(flag), true)],
            frame,
        );
        assert!(acts[1].is_empty() && acts[2].is_empty(), "{flag:#X}");
        assert_eq!(acting.hold_until, None, "no hold for what was not given");
        assert_eq!(acting.flags, flag, "its flags are still followed");
    }
    // What was dropped is not given late, once the body is free again.
    let acts = frames_of(
        &mut Acting::default(),
        &[
            (still(action::JUMPING), true),
            (still(action::JUMPING), false),
        ],
        frame,
    );
    assert!(acts[1].is_empty());
}

#[test]
fn a_crouch_comes_on_the_first_free_frame() {
    let crouched = still(action::CROUCHING);
    let mut acting = Acting::default();
    let acts = frames_of(
        &mut acting,
        &[(crouched, true), (crouched, true), (crouched, false)],
        Duration::from_millis(16),
    );
    assert!(acts[0].is_empty() && acts[1].is_empty());
    assert_eq!(acts[2], vec![Act::Duck]);
}

#[test]
fn falling_limp_getting_up_and_shots_are_never_held_back() {
    let firing = pose(Gait::Still, action::SHOOTING, None);
    let acts = frames_of(
        &mut Acting::default(),
        &[
            (still(0), true),
            (still(action::RAGDOLL), true),
            (still(0), true),
            (firing, true),
            (pose(Gait::Run, action::RELOADING, None), true),
        ],
        SHOT_EVERY,
    );
    assert_eq!(acts[1], vec![Act::FallLimp]);
    assert_eq!(acts[2], vec![Act::GetUp]);
    assert_eq!(
        acts[3],
        vec![Act::Shoot {
            aim: None,
            first: true,
            seated: false,
        }]
    );
    assert_eq!(acts[4], vec![Act::Reload { standing: false }]);
}
