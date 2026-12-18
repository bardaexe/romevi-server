// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The body pose lane's sample the wire pins hold (`body_pose.up`, `body_pose.down`).

use romevi_session::PlayerId;
use romevi_session::body_pose::{BodyPose, Place, Rig, Turn, lane};
use romevi_session::clip::{Clip, ClipSource};

use crate::common::Pins;

/// A body pose of a small rig with a place and a clip, up from its game and down to another.
pub(crate) fn pin_body_pose(pins: &mut Pins) {
    let pose = BodyPose {
        rig: Rig {
            model: 0x705E_61F2,
            bones: 5,
            print: 0x1234_5678,
        },
        sampled: 4321,
        turns: (0..4)
            .map(|bone| Turn {
                bone,
                rotation: [0.0, 0.0, 0.0, 1.0],
            })
            .chain([Turn {
                bone: 4,
                rotation: [0.5, -0.5, 0.5, 0.5],
            }])
            .collect(),
        places: (0..2)
            .map(|bone| Place {
                bone,
                offset: [0.0, 0.125, 1.0],
            })
            .collect(),
        clips: vec![Clip {
            dictionary: 0xDEAD_BEEF,
            clip: 0x0BAD_F00D,
            phase: 0x4000,
            rate: 100,
            flags: 0,
            source: ClipSource::Observed,
        }],
    };
    let bytes = pose.encode().unwrap();
    assert_eq!(BodyPose::decode(&bytes).unwrap().clips, pose.clips);
    pins.bytes("body_pose.up", &lane::up(9, &bytes).unwrap());
    pins.bytes(
        "body_pose.down",
        &lane::down(PlayerId::new(3), 9, &bytes).unwrap(),
    );
}
