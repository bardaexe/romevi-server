// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use romevi_session::body_pose::{BodyPose, MAX_BODY_POSE, Place, Rig, Turn};
use romevi_session::{PlayerId, Transform};

use super::board::{Board, MIN_GAP, ROUND_BUDGET, Refused, STALE};
use super::distances;
use super::tiers::{TIERS, due};

fn id(number: u64) -> PlayerId {
    PlayerId::new(number)
}

/// A pose of a small rig, numbered by when it was read.
fn pose(sampled: u32) -> Vec<u8> {
    BodyPose {
        rig: Rig {
            model: 7,
            bones: 4,
            print: 9,
        },
        sampled,
        turns: (0..4)
            .map(|bone| Turn {
                bone,
                rotation: [0.0, 0.0, 0.0, 1.0],
            })
            .collect(),
        places: (0..2)
            .map(|bone| Place {
                bone,
                offset: [0.0; 3],
            })
            .collect(),
        clips: Vec::new(),
    }
    .encode()
    .unwrap()
}

#[test]
fn the_nearest_come_every_round_the_farther_less_often() {
    // Player 1 at 10 m (first tier), player 2 at 50 m (second), player 3 at 100 m (third),
    // player 4 at 200 m (none).
    let others = [(id(3), 100.0), (id(1), 10.0), (id(4), 200.0), (id(2), 50.0)];
    let mut counts = [0usize; 5];
    for round in 0..6 {
        for player in due(round, &others) {
            counts[player.get() as usize] += 1;
        }
    }
    assert_eq!(counts, [0, 6, 3, 2, 0]);
    // Nearest first.
    let all = due(0, &[(id(6), 30.0), (id(3), 5.0)]);
    assert_eq!(all, vec![id(3), id(6)]);
}

#[test]
fn a_full_tier_sends_the_next_players_down_a_tier() {
    // Six players within 40 m: the nearest four in the first tier, two in the second.
    let others: Vec<(PlayerId, f32)> = (1..=6).map(|n| (id(n * 2), n as f32)).collect();
    let mut every_round = 0;
    for player in due(0, &others).into_iter().chain(due(1, &others)) {
        if player.get() <= 8 {
            every_round += 1;
        }
    }
    assert_eq!(every_round, 8);
    let shown: usize = (0..6).map(|round| due(round, &others).len()).sum();
    assert_eq!(shown, 4 * 6 + 2 * 3);
    // Past every tier's room: none.
    let crowd: Vec<(PlayerId, f32)> = (1..=40).map(|n| (id(n), 1.0)).collect();
    let most: usize = TIERS.iter().map(|tier| tier.players).sum();
    let passed: std::collections::BTreeSet<PlayerId> =
        (0..6).flat_map(|round| due(round, &crowd)).collect();
    assert_eq!(passed.len(), most);
    // Not a distance: left out.
    assert!(due(0, &[(id(1), f32::NAN)]).is_empty());
}

#[test]
fn a_pose_is_kept_when_newer_and_not_too_soon() {
    let start = Instant::now();
    let mut board = Board::default();
    assert_eq!(board.arrived(id(1), 1, (&pose(1), true), start), Ok(()));
    assert_eq!(
        board.arrived(id(1), 2, (&pose(2), true), start + MIN_GAP / 2),
        Err(Refused::TooSoon)
    );
    assert_eq!(
        board.arrived(id(1), 1, (&pose(2), true), start + MIN_GAP),
        Err(Refused::Old)
    );
    assert_eq!(
        board.arrived(id(1), 3, (b"not a pose", true), start + MIN_GAP),
        Err(Refused::Malformed)
    );
    assert_eq!(
        board.arrived(
            id(1),
            3,
            (&vec![0; MAX_BODY_POSE + 1], true),
            start + MIN_GAP
        ),
        Err(Refused::Malformed)
    );
    assert_eq!(
        board.arrived(id(1), 3, (&pose(3), true), start + MIN_GAP),
        Ok(())
    );
    // A game that started its count again, after a pause.
    let later = start + Duration::from_secs(2);
    assert_eq!(board.arrived(id(1), 1, (&pose(4), true), later), Ok(()));
    assert_eq!(board.players(), 1);
}

#[test]
fn each_game_is_passed_each_pose_once_while_it_is_fresh() {
    let start = Instant::now();
    let mut board = Board::default();
    let bytes = pose(1);
    board.arrived(id(2), 5, (&bytes, true), start).unwrap();
    let near = [(id(2), 5.0)];
    let passed = board.round(id(1), &near, start);
    assert_eq!(passed.len(), 1);
    assert_eq!((passed[0].sender, passed[0].sequence), (id(2), 5));
    assert_eq!(&passed[0].bytes[..], &bytes[..]);
    // Not again; another game is passed it too; the sender is not passed their own.
    assert!(board.round(id(1), &near, start).is_empty());
    assert_eq!(board.round(id(3), &near, start).len(), 1);
    assert!(board.round(id(2), &[(id(1), 5.0)], start).is_empty());
    // A newer one is passed; one gone stale is not.
    board
        .arrived(id(2), 6, (&pose(2), true), start + MIN_GAP)
        .unwrap();
    assert_eq!(board.round(id(1), &near, start + MIN_GAP).len(), 1);
    board
        .arrived(id(2), 7, (&pose(3), true), start + MIN_GAP * 2)
        .unwrap();
    let late = start + MIN_GAP * 2 + STALE + Duration::from_millis(1);
    assert!(board.round(id(1), &near, late).is_empty());
    // A player not shown to the game is never passed on.
    assert!(board.round(id(4), &[], start + MIN_GAP * 2).is_empty());
}

/// A pose of a rig of `bones` bones, every one turned.
fn pose_of(bones: u16) -> Vec<u8> {
    BodyPose {
        rig: Rig {
            model: 7,
            bones,
            print: 9,
        },
        sampled: 1,
        turns: (0..bones)
            .map(|bone| Turn {
                bone,
                rotation: [0.0, 0.0, 0.0, 1.0],
            })
            .collect(),
        places: (0..2)
            .map(|bone| Place {
                bone,
                offset: [0.0; 3],
            })
            .collect(),
        clips: Vec::new(),
    }
    .encode()
    .unwrap()
}

#[test]
fn a_round_passes_no_more_than_its_budget_nearest_first() {
    let start = Instant::now();
    let mut board = Board::default();
    // Near the largest a datagram holds.
    let large = pose_of(150);
    assert!(large.len() * 10 > MAX_BODY_POSE * 9);
    // Fourteen players, all due in an even round (even numbers): more than the budget holds.
    let near: Vec<(PlayerId, f32)> = (1..=14).map(|n| (id(n * 2), n as f32)).collect();
    for (sender, _) in &near {
        board.arrived(*sender, 1, (&large, true), start).unwrap();
    }
    board.round(id(1), &[], start);
    let passed = board.round(id(1), &near, start);
    let fits = ROUND_BUDGET / large.len();
    assert!(fits < near.len());
    assert_eq!(passed.len(), fits);
    let senders: Vec<PlayerId> = passed.iter().map(|one| one.sender).collect();
    assert_eq!(
        senders,
        near[..fits].iter().map(|(id, _)| *id).collect::<Vec<_>>()
    );
    // The rest come in the next round they are due in.
    board.round(id(1), &near, start);
    assert_eq!(board.round(id(1), &near, start).len(), near.len() - fits);
}

#[test]
fn players_heard_from_no_more_are_forgotten() {
    let start = Instant::now();
    let mut board = Board::default();
    board.arrived(id(2), 1, (&pose(1), true), start).unwrap();
    board.round(id(1), &[(id(2), 1.0)], start);
    board.prune(start + super::board::FORGET_AFTER + Duration::from_secs(1));
    assert_eq!(board.players(), 0);
    board.arrived(id(3), 1, (&pose(1), true), start).unwrap();
    board.clear();
    assert_eq!(board.players(), 0);
}

#[test]
fn distances_are_from_the_viewer_to_each_player_shown() {
    let at = Transform::new([0.0, 0.0, 0.0], 0.0).unwrap();
    let there = Transform::new([3.0, 4.0, 0.0], 0.0).unwrap();
    let others = [(id(2), Some(there)), (id(3), None), (id(4), Some(there))];
    // Player 4 is near but the view does not show them: their pose is not passed on.
    let shown = [id(2), id(3)].into_iter().collect();
    assert_eq!(distances(Some(at), &others, &shown), vec![(id(2), 5.0)]);
    assert!(distances(None, &others, &shown).is_empty());
    assert!(distances(Some(at), &others, &Default::default()).is_empty());
}

#[test]
fn without_clips_a_pose_is_passed_on_without_them() {
    let start = Instant::now();
    let mut with_clip = BodyPose::decode(&pose(1)).unwrap();
    let mut clip = romevi_session::clip::Clip::script(1, 2, 0);
    clip.source = romevi_session::clip::ClipSource::Observed;
    with_clip.clips.push(clip);
    let bytes = with_clip.encode().unwrap();
    let mut board = Board::default();
    board.arrived(id(2), 1, (&bytes, false), start).unwrap();
    board.arrived(id(3), 1, (&bytes, true), start).unwrap();
    let passed = board.round(id(1), &[(id(2), 1.0), (id(3), 2.0)], start);
    let clips: Vec<usize> = passed
        .iter()
        .map(|one| BodyPose::decode(&one.bytes).unwrap().clips.len())
        .collect();
    assert_eq!(clips, vec![0, 1]);
}
