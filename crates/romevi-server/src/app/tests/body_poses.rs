// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use std::time::Duration;

use romevi_link::Connection;
use romevi_session::Transform;
use romevi_session::body_pose::lane::Arrived;
use romevi_session::body_pose::{BodyPose, Place, Rig, Turn};

use crate::{Server, ServerOptions};

/// How long a test waits for what the server sends.
const WAIT: Duration = Duration::from_secs(5);
/// How long a game waits for poses after one of its syncs.
const POSES_WAIT: Duration = Duration::from_millis(300);
/// How many times a game syncs before a test gives up on a pose.
const TRIES: usize = 10;

fn place(x: f32) -> Transform {
    Transform::new([x, 0.0, 0.0], 0.0).unwrap()
}

fn pose() -> Vec<u8> {
    BodyPose {
        rig: Rig {
            model: 0x705E_61F2,
            bones: 6,
            print: 0xABCD,
        },
        sampled: 77,
        turns: (0..6)
            .map(|bone| Turn {
                bone,
                rotation: [0.0, 0.0, 0.0, 1.0],
            })
            .collect(),
        places: (0..2)
            .map(|bone| Place {
                bone,
                offset: [0.0, 0.0, 1.0],
            })
            .collect(),
        clips: Vec::new(),
    }
    .encode()
    .unwrap()
}

/// Two games in the world 5 m apart, each having seen the other.
fn two_games() -> (Server, Connection, Connection, u32) {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let mut sender = Connection::join(address, "sender", "").unwrap();
    let mut watcher = Connection::join(address, "watcher", "").unwrap();
    sender.report_loaded(0).unwrap();
    watcher.report_loaded(0).unwrap();
    let mut sequence = 0;
    for _ in 0..2 {
        for (game, x) in [(&mut sender, 0.0), (&mut watcher, 5.0)] {
            sequence += 1;
            game.synchronize_waiting(0, sequence, Some(place(x)), &[], WAIT)
                .unwrap();
        }
    }
    (server, sender, watcher, sequence)
}

/// The sender sends a pose and the watcher syncs, until a pose comes or the tries run out.
fn watch(sender: &mut Connection, watcher: &mut Connection, sequence: &mut u32) -> Vec<Arrived> {
    for _ in 0..TRIES {
        sender.send_body_pose(&pose()).unwrap();
        *sequence += 1;
        watcher
            .synchronize_waiting(0, *sequence, Some(place(5.0)), &[], WAIT)
            .unwrap();
        let poses = watcher.body_poses_waiting(POSES_WAIT).unwrap();
        if !poses.is_empty() {
            return poses;
        }
    }
    Vec::new()
}

#[test]
fn a_player_s_pose_is_passed_to_the_game_near_them() {
    let (_server, mut sender, mut watcher, mut sequence) = two_games();
    let poses = watch(&mut sender, &mut watcher, &mut sequence);
    assert_eq!(poses.len(), 1);
    assert_eq!(poses[0].sender, sender.player_id);
    assert_eq!(poses[0].pose, pose());
    assert!(poses[0].sequence >= 1);
    // The sender is not passed their own.
    sequence += 1;
    sender
        .synchronize_waiting(0, sequence, Some(place(0.0)), &[], WAIT)
        .unwrap();
    assert!(
        sender
            .body_poses_waiting(POSES_WAIT)
            .unwrap()
            .iter()
            .all(|arrived| arrived.sender != sender.player_id)
    );
}

#[test]
fn poses_are_passed_on_whatever_the_old_switches_say() {
    let (server, mut sender, mut watcher, mut sequence) = two_games();
    for name in ["body_poses", "body_pose_clips"] {
        server
            .shared
            .convars
            .write()
            .unwrap()
            .insert(name.to_owned(), "off".to_owned());
    }
    assert!(!watch(&mut sender, &mut watcher, &mut sequence).is_empty());
    assert_eq!(server.shared.body_poses.lock().unwrap().players(), 1);
}
