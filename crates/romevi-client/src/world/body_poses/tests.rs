// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::Duration;

use romevi_game::pose::{clips, sample};
use romevi_session::body_pose::{BodyPose, PLACE_LIMIT, Rig};
use romevi_session::clip::{PHASE_END, RATE_UNIT};
use romevi_session::{PlayerId, Transform};

use super::send::{clip_of, pose};
use super::show::shown_of;
use super::{AUDIENCE, HIT_HOLD, HIT_RETURN, arrived, outgoing, watched, weight};

const STILL: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

#[test]
fn a_hit_stand_in_is_the_game_s_and_comes_back_to_the_pose() {
    assert_eq!(weight(None), 1.0);
    assert_eq!(weight(Some(Duration::ZERO)), 0.0);
    assert_eq!(weight(Some(HIT_HOLD - Duration::from_millis(1))), 0.0);
    assert_eq!(weight(Some(HIT_HOLD + HIT_RETURN / 2)), 0.5);
    assert_eq!(weight(Some(HIT_HOLD + HIT_RETURN * 2)), 1.0);
}

#[test]
fn poses_go_out_only_while_someone_is_near() {
    let near = Transform::new([AUDIENCE - 1.0, 0.0, 0.0], 0.0).unwrap();
    let far = Transform::new([AUDIENCE + 1.0, 0.0, 0.0], 0.0).unwrap();
    assert!(watched(
        [0.0; 3],
        &[(PlayerId::new(2), far), (PlayerId::new(3), near)]
    ));
    assert!(!watched([0.0; 3], &[(PlayerId::new(2), far)]));
    assert!(!watched([0.0; 3], &[]));
}

#[test]
fn the_chosen_bones_make_a_pose_and_come_back_as_shown() {
    let rig = Rig {
        model: 0xABCD,
        bones: 6,
        print: 0x1234,
    };
    let chosen = sample::Chosen {
        turns: (0..6).map(|bone| (bone, STILL)).collect(),
        places: vec![
            (0, [0.0, 0.0, 1.0]),
            (1, [0.0, 0.1, 0.0]),
            // Too far for the wire: left out.
            (4, [PLACE_LIMIT + 1.0, 0.0, 0.0]),
        ],
    };
    let made = pose(rig, &chosen, Vec::new());
    assert_eq!(made.places.len(), 2);
    let back = BodyPose::decode(&made.encode().unwrap()).unwrap();
    let shown = shown_of(&back);
    assert_eq!(shown.turns.len(), 6);
    assert!(shown.turns.iter().all(Option::is_some));
    assert_eq!(
        shown.places,
        vec![(0, [0.0, 0.0, 1.0]), (1, [0.0, 0.1, 0.0])]
    );
}

#[test]
fn a_played_clip_goes_out_by_its_phase() {
    let playing = clips::Playing {
        dictionary: 7,
        clip: 9,
        time: 1.0,
        length: 2.0,
    };
    let clip = clip_of(&playing).unwrap();
    assert_eq!((clip.dictionary, clip.clip), (7, 9));
    assert_eq!(clip.phase, (f32::from(PHASE_END) / 2.0).round() as u16);
    assert_eq!(f32::from(clip.rate), RATE_UNIT);
    // A clip without a dictionary cannot be played elsewhere.
    assert!(
        clip_of(&clips::Playing {
            dictionary: 0,
            ..playing
        })
        .is_none()
    );
}

#[test]
fn the_session_thread_and_the_frame_hand_over_the_newest() {
    use romevi_session::body_pose::lane::Arrived;
    let one = |sequence: u32| Arrived {
        sender: PlayerId::new(5),
        sequence,
        pose: vec![1],
    };
    arrived(vec![one(1), one(2)]);
    arrived(vec![one(3)]);
    let kept = super::INCOMING.lock().unwrap().clone();
    assert_eq!(kept.iter().map(|a| a.sequence).collect::<Vec<_>>(), vec![3]);
    super::clear();
    assert!(super::INCOMING.lock().unwrap().is_empty());
    assert!(outgoing().is_none());
}
