// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where the listener is, the way they face, and where the other players are: what places each
//! voice in the mix. Plain values in, from the frame.

use std::collections::HashMap;

use romevi_session::{PlayerId, Transform};
use romevi_voice::state::Scene;

/// The listener as the frame reads them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Listener {
    /// Where their ped is, in metres.
    pub(crate) position: [f32; 3],
    /// The ped's heading, in degrees.
    pub(crate) heading: f32,
    /// The unit vector the gameplay camera looks along, when the game has one.
    pub(crate) camera: Option<[f32; 3]>,
}

/// Below this horizontal length a direction looks too nearly straight up or down to say which
/// way the listener faces.
const MIN_HORIZONTAL: f32 = 0.1;

/// A direction in the horizontal plane, made unit length; none when it is too short or not a
/// number.
fn horizontal(direction: [f32; 3]) -> Option<[f32; 2]> {
    let length = direction[0].hypot(direction[1]);
    (length.is_finite() && length >= MIN_HORIZONTAL)
        .then(|| [direction[0] / length, direction[1] / length])
}

/// The way a ped turned `heading` degrees faces (the game's heading: 0 is north, +y, and it
/// turns towards the west).
fn heading_facing(heading: f32) -> Option<[f32; 2]> {
    let yaw = heading.to_radians();
    horizontal([-yaw.sin(), yaw.cos(), 0.0])
}

/// The scene for this frame: none without a listener. The listener faces the way the camera
/// looks, else the way their ped is turned, else no way (every voice in the middle).
pub(super) fn scene(
    listener: Option<&Listener>,
    others: &[(PlayerId, Transform)],
) -> Option<Scene> {
    let listener = listener?;
    let facing = listener
        .camera
        .and_then(horizontal)
        .or_else(|| heading_facing(listener.heading))
        .unwrap_or([0.0, 0.0]);
    let speakers: HashMap<u64, [f32; 3]> = others
        .iter()
        .map(|(id, transform)| (id.get(), transform.position()))
        .collect();
    Some(Scene {
        position: listener.position,
        facing,
        speakers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_voice::codec::gains;

    fn other(id: u64, position: [f32; 3]) -> (PlayerId, Transform) {
        (PlayerId::new(id), Transform::new(position, 0.0).unwrap())
    }

    #[test]
    fn the_camera_decides_which_ear_hears() {
        // Looking north (+y), a speaker to the east (+x): louder on the right.
        let north = Listener {
            position: [0.0; 3],
            heading: 180.0,
            camera: Some([0.0, 1.0, 0.0]),
        };
        let others = [other(4, [10.0, 0.0, 0.0])];
        let scene = scene(Some(&north), &others).unwrap();
        assert_eq!(scene.speakers[&4], [10.0, 0.0, 0.0]);
        let [left, right] = gains((scene.position, scene.facing), scene.speakers[&4], 30.0);
        assert!(right > left, "{left} {right}");
    }

    #[test]
    fn a_camera_looking_down_falls_back_to_the_heading_and_none_is_no_scene() {
        let down = Listener {
            position: [0.0; 3],
            heading: 90.0,
            camera: Some([0.0, 0.0, -1.0]),
        };
        // Heading 90 degrees faces west (-x).
        let facing = scene(Some(&down), &[]).unwrap().facing;
        assert!(
            (facing[0] + 1.0).abs() < 1e-5 && facing[1].abs() < 1e-5,
            "{facing:?}"
        );
        let lost = Listener {
            heading: f32::NAN,
            camera: None,
            ..down
        };
        assert_eq!(scene(Some(&lost), &[]).unwrap().facing, [0.0, 0.0]);
        assert!(scene(None, &[other(1, [1.0, 0.0, 0.0])]).is_none());
    }
}
