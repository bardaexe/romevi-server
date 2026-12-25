// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::{Duration, Instant};

use super::lane::{Inbox, RESTART_AFTER, down, newer, read_down, read_up, up};
use super::playback::{MAX_KEPT, Playback, STALE_MS};
use super::*;
use crate::PlayerId;
use crate::clip::{ClipSource, phase_units, rate_units};
use crate::datagram::{self, BODY_POSE, MOTION};

/// No turn at all.
const STILL: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

fn rig(bones: u16) -> Rig {
    Rig {
        model: 0x0BAD_F00D,
        bones,
        print: 0x1234_5678,
    }
}

/// A pose of a rig of `bones` bones with every bone turned by `rotation` and the required
/// places (those the rig has) at `place`.
fn pose(bones: u16, rotation: [f32; 4], place: [f32; 3]) -> BodyPose {
    BodyPose {
        rig: rig(bones),
        sampled: 4321,
        turns: (0..bones).map(|bone| Turn { bone, rotation }).collect(),
        places: (0..REQUIRED_PLACES.min(bones))
            .map(|bone| Place {
                bone,
                offset: place,
            })
            .collect(),
        clips: Vec::new(),
    }
}

fn unit(rotation: [f32; 4]) -> [f32; 4] {
    let length = rotation.iter().map(|part| part * part).sum::<f32>().sqrt();
    rotation.map(|part| part / length)
}

/// How near two rotations are: 1 when they turn the same way.
fn alike(a: [f32; 4], b: [f32; 4]) -> f32 {
    (0..4).map(|part| a[part] * b[part]).sum::<f32>().abs()
}

#[test]
fn rotations_survive_six_bytes() {
    for rotation in [
        STILL,
        [0.5, -0.5, 0.5, -0.5],
        [0.8, 0.1, -0.55, 0.2],
        [-0.9, 0.3, 0.2, 0.1],
        [0.0, 1.0, 0.0, 0.0],
    ] {
        let rotation = unit(rotation);
        let back = unpack_turn(pack_turn(rotation)).unwrap();
        assert!(alike(rotation, back) > 0.999_99, "{rotation:?} {back:?}");
    }
    // Not of unit length: made so. Nothing at all: no turn.
    let back = unpack_turn(pack_turn([0.0, 0.0, 0.0, 3.0])).unwrap();
    assert!(alike(back, STILL) > 0.999_99);
    let back = unpack_turn(pack_turn([0.0; 4])).unwrap();
    assert!(alike(back, STILL) > 0.999_99);
}

#[test]
fn bytes_that_cannot_be_a_rotation_are_not_one() {
    // Every kept part at its largest: more than the rebuilt one.
    let all = (1u64 << 45) - 1;
    let bytes = all.to_le_bytes();
    assert!(unpack_turn([bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5]]).is_none());
    // A bit past the used ones.
    assert!(unpack_turn([0, 0, 0, 0, 0, 0x80]).is_none());
}

#[test]
fn a_pose_reads_back_as_it_was_written() {
    let turn = unit([0.1, 0.2, 0.3, 0.9]);
    let mut sent = pose(11, turn, [0.125, -0.25, 0.9]);
    sent.places.push(Place {
        bone: 8,
        offset: [0.001, 0.0, -0.004],
    });
    sent.clips.push(Clip {
        dictionary: 0xDEAD_BEEF,
        clip: 0x1234_5678,
        phase: phase_units(0.25),
        rate: rate_units(1.0),
        flags: 0,
        source: ClipSource::Observed,
    });
    let bytes = sent.encode().unwrap();
    assert_eq!(
        bytes.len(),
        HEADER + mask_bytes(11) + 11 * TURN_BYTES + 1 + 3 * PLACE_BYTES + 1 + CLIP_BYTES
    );
    // Eleven bones: a mask of two bytes, the bits past the last bone clear.
    assert_eq!(&bytes[HEADER..HEADER + 2], &[0xFF, 0x07]);
    let back = BodyPose::decode(&bytes).unwrap();
    assert_eq!((back.rig, back.sampled), (sent.rig, sent.sampled));
    assert_eq!(back.turns.len(), 11);
    assert!(
        back.turns
            .iter()
            .all(|got| alike(got.rotation, turn) > 0.999_99)
    );
    assert_eq!(back.places, sent.places);
    assert_eq!(back.clips, sent.clips);
    // One byte less, one more, or a bit past the last bone: refused.
    assert!(BodyPose::decode(&bytes[..bytes.len() - 1]).is_err());
    assert!(BodyPose::decode(&[&bytes[..], &[0]].concat()).is_err());
    let mut past = bytes.clone();
    past[HEADER + 1] |= 0x80;
    assert!(BodyPose::decode(&past).is_err());
}

#[test]
fn a_pose_needs_its_body_s_base() {
    let mut no_root = pose(8, STILL, [0.0; 3]);
    no_root.turns.retain(|turn| turn.bone != 2);
    assert!(no_root.encode().is_err());
    let mut no_place = pose(8, STILL, [0.0; 3]);
    no_place.places.retain(|place| place.bone != 1);
    assert!(no_place.encode().is_err());
    // A rig of fewer bones than the required ones needs only those it has.
    assert!(pose(1, STILL, [0.0; 3]).encode().is_ok());
}

#[test]
fn what_cannot_be_sent_is_refused() {
    let fine = pose(8, STILL, [0.0; 3]);
    let refused = |change: &dyn Fn(&mut BodyPose)| {
        let mut pose = fine.clone();
        change(&mut pose);
        pose.encode().is_err()
    };
    assert!(refused(&|pose| pose.rig.bones = 0));
    assert!(refused(&|pose| pose.rig.bones = MAX_BONES + 1));
    assert!(refused(&|pose| pose.turns.push(Turn {
        bone: 8,
        rotation: STILL
    })));
    assert!(refused(&|pose| pose.turns.push(Turn {
        bone: 5,
        rotation: STILL
    })));
    assert!(refused(
        &|pose| pose.turns[5].rotation = [f32::NAN, 0.0, 0.0, 1.0]
    ));
    assert!(refused(
        &|pose| pose.turns[5].rotation = [0.0, 0.0, 0.0, 2.0]
    ));
    assert!(refused(
        &|pose| pose.places[0].offset[2] = PLACE_LIMIT + 0.01
    ));
    assert!(refused(&|pose| pose.places[0].offset[2] = f32::INFINITY));
    assert!(refused(&|pose| pose.places.extend((2..8).map(|bone| {
        Place {
            bone,
            offset: [0.0; 3],
        }
    }))));
    assert!(refused(&|pose| pose.clips.push(Clip::script(0, 1, 0))));
    assert!(refused(&|pose| {
        let clip = Clip::script(1, 1, 0);
        pose.clips = vec![clip; MAX_CLIPS + 1];
    }));
}

#[test]
fn a_whole_person_fits_one_datagram() {
    // A person's rig: some 560 bones, of which an animation moves at most what fits.
    let bones = 560;
    let fits = turns_that_fit(bones, MAX_PLACES, MAX_CLIPS);
    assert!(fits >= 130, "{fits}");
    let mut full = pose(bones, STILL, [0.0; 3]);
    full.turns.truncate(fits);
    full.places = (0..MAX_PLACES as u16)
        .map(|bone| Place {
            bone,
            offset: [0.0; 3],
        })
        .collect();
    full.clips = vec![Clip::script(1, 2, 0); MAX_CLIPS];
    full.clips
        .iter_mut()
        .for_each(|clip| clip.source = ClipSource::Observed);
    let bytes = full.encode().unwrap();
    assert!(bytes.len() <= MAX_BODY_POSE && bytes.len() + TURN_BYTES > MAX_BODY_POSE);
    // One turn more does not fit.
    full.turns.push(Turn {
        bone: fits as u16,
        rotation: STILL,
    });
    assert!(full.encode().is_err());
}

#[test]
fn a_bad_turn_drops_that_bone_or_the_whole_pose() {
    let bytes = pose(8, STILL, [0.0; 3]).encode().unwrap();
    let turn_at = |bone: usize| HEADER + mask_bytes(8) + bone * TURN_BYTES;
    let impossible = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x1F];
    assert!(unpack_turn(impossible).is_none());
    let mut odd = bytes.clone();
    odd[turn_at(6)..turn_at(7)].copy_from_slice(&impossible);
    let back = BodyPose::decode(&odd).unwrap();
    assert!(back.turns.iter().all(|turn| turn.bone != 6));
    assert_eq!(back.turns.len(), 7);
    let mut root = bytes;
    root[turn_at(1)..turn_at(2)].copy_from_slice(&impossible);
    assert!(BodyPose::decode(&root).is_err());
}

#[test]
fn the_lane_carries_poses_up_and_down() {
    let bytes = pose(8, STILL, [0.0; 3]).encode().unwrap();
    let sent = up(7, &bytes).unwrap();
    assert_eq!(&sent[..datagram::HEADER], &[BODY_POSE, 0, 7, 0, 0, 0, 0, 1]);
    let packet = datagram::decode(&sent).unwrap();
    assert_eq!(read_up(&packet), Some((7, &bytes[..])));
    assert_eq!(read_down(&packet), None);
    let passed = down(PlayerId::new(3), 7, &bytes).unwrap();
    let packet = datagram::decode(&passed).unwrap();
    assert_eq!(read_down(&packet), Some((PlayerId::new(3), 7, &bytes[..])));
    assert_eq!(read_up(&packet), None);
    // The largest pose still fits one datagram once its sender is named.
    assert!(down(PlayerId::new(3), 7, &[0; MAX_BODY_POSE]).is_ok());
    assert!(down(PlayerId::new(3), 7, &[0; MAX_BODY_POSE + 1]).is_err());
    // A player number past 32 bits is not passed on.
    assert!(down(PlayerId::new(u64::from(u32::MAX) + 1), 7, &bytes).is_err());
}

#[test]
fn a_pose_is_never_taken_for_a_view() {
    let start = Instant::now();
    let mut motion = datagram::Lane::new(start);
    let (sequence, _) = motion.outgoing(MOTION, b"sync", start).unwrap().unwrap();
    motion.sent(MOTION, sequence, true, start);
    let pose = down(PlayerId::new(2), sequence, b"pose").unwrap();
    motion.incoming(&pose, start).unwrap();
    assert!(motion.take().is_empty());
}

#[test]
fn the_inbox_keeps_each_player_s_newest() {
    let start = Instant::now();
    let mut inbox = Inbox::default();
    let one = PlayerId::new(1);
    let two = PlayerId::new(2);
    inbox.incoming(&down(one, 5, b"five").unwrap(), start);
    inbox.incoming(&down(one, 4, b"four").unwrap(), start);
    inbox.incoming(&down(two, 1, b"other").unwrap(), start);
    inbox.incoming(&down(one, 6, b"six").unwrap(), start);
    // What is not the lane's, or not a pose passed on, is ignored.
    inbox.incoming(&up(9, b"mine").unwrap(), start);
    inbox.incoming(b"junk", start);
    let taken = inbox.take();
    let got: Vec<(u64, u32, &[u8])> = taken
        .iter()
        .map(|arrived| (arrived.sender.get(), arrived.sequence, &arrived.pose[..]))
        .collect();
    assert_eq!(got, vec![(1, 6, &b"six"[..]), (2, 1, &b"other"[..])]);
    assert!(inbox.take().is_empty());
    // A late one is not taken; a sender silent long enough starts its count again.
    inbox.incoming(&down(one, 3, b"late").unwrap(), start);
    assert!(inbox.take().is_empty());
    let later = start + RESTART_AFTER + Duration::from_millis(1);
    inbox.incoming(&down(one, 1, b"again").unwrap(), later);
    assert_eq!(inbox.take().len(), 1);
    assert!(newer(None, 1, start));
    assert!(!newer(Some((2, start)), 2, start));
}

fn at(pose: &BodyPose, sampled: u32) -> BodyPose {
    BodyPose {
        sampled,
        ..pose.clone()
    }
}

#[test]
fn poses_are_shown_at_the_player_s_delay() {
    let player = PlayerId::new(4);
    let base = pose(4, STILL, [0.0; 3]);
    let mut playback = Playback::default();
    assert!(playback.shown(player, 0.0, 100.0).is_none());
    playback.receive(player, at(&base, 1000), 1000.0);
    playback.receive(player, at(&base, 1050), 1050.0);
    playback.receive(player, at(&base, 1100), 1100.0);
    // 100 ms behind 1125: halfway from the first to the second.
    let shown = playback.shown(player, 1125.0, 100.0).unwrap();
    assert_eq!((shown.from.sampled, shown.to.sampled), (1000, 1050));
    assert!((shown.fraction - 0.5).abs() < 0.01);
    // Before the first: the first. Past the newest: the newest.
    let early = playback.shown(player, 1000.0, 100.0).unwrap();
    assert_eq!((early.from.sampled, early.to.sampled), (1000, 1000));
    let late = playback.shown(player, 1300.0, 100.0).unwrap();
    assert_eq!(
        (late.from.sampled, late.to.sampled, late.fraction),
        (1100, 1100, 1.0)
    );
    // Too long without a pose: none, and the player is forgotten later.
    assert!(
        playback
            .shown(player, 1100.0 + 100.0 + STALE_MS + 1.0, 100.0)
            .is_none()
    );
    playback.prune(1100.0 + 2.0 * STALE_MS + 1.0);
    assert_eq!(playback.players().count(), 0);
}

#[test]
fn a_pose_that_came_late_is_shown_when_it_was_read() {
    let player = PlayerId::new(4);
    let base = pose(4, STILL, [0.0; 3]);
    let mut playback = Playback::default();
    // Read every 50 ms on a clock of their own, the odd ones 60 ms late: each comes after the
    // next one.
    for (n, late) in [(0u32, 0.0), (2, 0.0), (1, 60.0), (4, 0.0), (3, 60.0)] {
        let came = 1000.0 + f64::from(n) * 50.0 + late;
        playback.receive(player, at(&base, 7_000 + n * 50), came);
    }
    for (local, from, to) in [
        (1175.0, 7050, 7100),
        (1225.0, 7100, 7150),
        (1275.0, 7150, 7200),
    ] {
        let shown = playback.shown(player, local, 100.0).unwrap();
        assert_eq!((shown.from.sampled, shown.to.sampled), (from, to));
        assert!((shown.fraction - 0.5).abs() < 0.01, "{}", shown.fraction);
    }
    // Their game began anew: its clock starts again, and so do their poses.
    playback.receive(player, at(&base, 3), 1300.0);
    let shown = playback.shown(player, 1400.0, 100.0).unwrap();
    assert_eq!(shown.from.sampled, 3);
}

#[test]
fn a_new_rig_is_not_gone_through_and_few_poses_are_kept() {
    let player = PlayerId::new(4);
    let mut playback = Playback::default();
    let old = at(&pose(4, STILL, [0.0; 3]), 0);
    let mut new = pose(5, STILL, [0.0; 3]);
    new.sampled = 100;
    playback.receive(player, old, 0.0);
    playback.receive(player, new, 100.0);
    let shown = playback.shown(player, 50.0, 0.0).unwrap();
    assert_eq!(shown.from.rig.bones, 5);
    for index in 0..(MAX_KEPT as u32 + 4) {
        playback.receive(
            player,
            at(&pose(4, STILL, [0.0; 3]), 200 + index),
            200.0 + f64::from(index),
        );
    }
    // Only the last few: the oldest kept is shown before any of them.
    let first = playback.shown(player, 0.0, 0.0).unwrap();
    assert_eq!(first.from.sampled, 204);
}
