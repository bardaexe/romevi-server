// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A quad in the world seen by the game's camera: the axes a rotation turns, where the quad's
//! corners land in clip space, and whether it is drawn at all. Plain arithmetic, no game.
//!
//! Rotations are as the game gives an entity's or the camera's (rotation order 2): pitch about
//! x, roll about y, heading about z, applied roll first, then pitch, then heading. Unturned, the
//! forward axis is north (+y), right is east (+x), up is +z.

use romevi_session::nui::dui::{DRAW_DISTANCE, Quad};

/// The nearest a corner may be in front of the camera before the GPU clips it, in metres.
pub(super) const NEAR: f32 = 0.05;
/// The farthest, in metres: well past [`DRAW_DISTANCE`], so a drawn quad is never cut there.
pub(super) const FAR: f32 = 10_000.0;

pub(super) type Vector = [f32; 3];

/// How the game's camera numbers are read: in degrees or radians, and whether its field of view
/// is the vertical one or the horizontal one. The self-check ([`super::camera`]) picks one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Convention {
    pub(crate) radians: bool,
    pub(crate) horizontal_fov: bool,
}

impl Default for Convention {
    /// What the game's code says: radians, and the vertical field of view.
    fn default() -> Self {
        Self::ALL[0]
    }
}

impl Convention {
    /// Every convention the self-check tries, the expected one first.
    pub(crate) const ALL: [Convention; 4] = [
        Convention {
            radians: true,
            horizontal_fov: false,
        },
        Convention {
            radians: true,
            horizontal_fov: true,
        },
        Convention {
            radians: false,
            horizontal_fov: false,
        },
        Convention {
            radians: false,
            horizontal_fov: true,
        },
    ];
}

/// The camera, as one frame read it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Camera {
    pub(crate) position: Vector,
    /// Pitch, roll and heading, as the game gave them.
    pub(crate) rotation: Vector,
    /// The field of view, as the game gave it (degrees).
    pub(crate) fov: f32,
    pub(crate) convention: Convention,
}

/// The right, forward and up axes `rotation` turns the world's into.
pub(super) fn basis(rotation: Vector, radians: bool) -> [Vector; 3] {
    let angle = |value: f32| if radians { value } else { value.to_radians() };
    let (pitch, roll, heading) = (angle(rotation[0]), angle(rotation[1]), angle(rotation[2]));
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    let (sin_roll, cos_roll) = roll.sin_cos();
    let (sin_heading, cos_heading) = heading.sin_cos();
    // The columns of Rz(heading) * Rx(pitch) * Ry(roll).
    let right = [
        cos_heading * cos_roll - sin_heading * sin_pitch * sin_roll,
        sin_heading * cos_roll + cos_heading * sin_pitch * sin_roll,
        -cos_pitch * sin_roll,
    ];
    let forward = [-sin_heading * cos_pitch, cos_heading * cos_pitch, sin_pitch];
    let up = [
        cos_heading * sin_roll + sin_heading * sin_pitch * cos_roll,
        sin_heading * sin_roll - cos_heading * sin_pitch * cos_roll,
        cos_pitch * cos_roll,
    ];
    [right, forward, up]
}

fn dot(a: Vector, b: Vector) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `a + b * scale`.
fn along(a: Vector, b: Vector, scale: f32) -> Vector {
    [
        a[0] + b[0] * scale,
        a[1] + b[1] * scale,
        a[2] + b[2] * scale,
    ]
}

impl Camera {
    /// `point` in clip space (x, y, z, w) for a picture `aspect` wide for each unit high.
    pub(crate) fn clip(&self, point: Vector, aspect: f32) -> [f32; 4] {
        let [right, forward, up] = basis(self.rotation, self.convention.radians);
        let offset = sub(point, self.position);
        let (x, y, depth) = (dot(offset, right), dot(offset, up), dot(offset, forward));
        let half = (self.fov.to_radians() / 2.0).tan();
        let (half_width, half_height) = if self.convention.horizontal_fov {
            (half, half / aspect)
        } else {
            (half * aspect, half)
        };
        [
            x / half_width,
            y / half_height,
            (depth - NEAR) * FAR / (FAR - NEAR),
            depth,
        ]
    }

    /// Where `point` shows on the screen, from 0 to 1 from the top left, as the game's
    /// `GET_SCREEN_COORD_FROM_WORLD_COORD` says it; none behind the camera.
    pub(crate) fn screen(&self, point: Vector, aspect: f32) -> Option<(f32, f32)> {
        let [x, y, _, w] = self.clip(point, aspect);
        (w > NEAR).then(|| ((x / w + 1.0) / 2.0, (1.0 - y / w) / 2.0))
    }
}

/// The four corners of `quad`, top left, top right, bottom left, bottom right as its page reads,
/// and the way its page faces.
pub(super) fn corners(quad: &Quad) -> ([Vector; 4], Vector) {
    let [right, forward, up] = basis(quad.rotation, false);
    // Read from the front, the page's right is the quad's left.
    let (across, half_width, half_height) = (right, quad.width / 2.0, quad.height / 2.0);
    let corner = |side: f32, height: f32| {
        along(
            along(quad.position, across, -side * half_width),
            up,
            height * half_height,
        )
    };
    (
        [
            corner(-1.0, 1.0),
            corner(1.0, 1.0),
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
        ],
        forward,
    )
}

/// How far `point` is from the nearest point of `quad`, in metres.
fn distance(quad: &Quad, point: Vector) -> f32 {
    let [right, forward, up] = basis(quad.rotation, false);
    let offset = sub(point, quad.position);
    let across = dot(offset, right).abs() - quad.width / 2.0;
    let high = dot(offset, up).abs() - quad.height / 2.0;
    let out = dot(offset, forward);
    (across.max(0.0).powi(2) + high.max(0.0).powi(2) + out.powi(2)).sqrt()
}

/// The quad's corners in clip space, in [`corners`]' order, when the camera sees its front
/// within [`DRAW_DISTANCE`] and any of it may be on the picture; none otherwise.
pub(crate) fn project(camera: &Camera, quad: &Quad, aspect: f32) -> Option<[[f32; 4]; 4]> {
    let (points, facing) = corners(quad);
    // Its back is not drawn.
    if dot(sub(camera.position, quad.position), facing) <= 0.0 {
        return None;
    }
    if distance(quad, camera.position) > DRAW_DISTANCE {
        return None;
    }
    let clip = points.map(|point| camera.clip(point, aspect));
    // All of it out past one side of the picture, or behind the camera.
    let outside = [
        |c: &[f32; 4]| c[0] < -c[3],
        |c: &[f32; 4]| c[0] > c[3],
        |c: &[f32; 4]| c[1] < -c[3],
        |c: &[f32; 4]| c[1] > c[3],
        |c: &[f32; 4]| c[2] < 0.0,
    ];
    if outside.iter().any(|out| clip.iter().all(out)) {
        return None;
    }
    Some(clip)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f32 = 16.0 / 9.0;

    /// The game's camera at `position`, turned `heading` degrees (the game gives radians).
    fn camera(position: Vector, heading: f32) -> Camera {
        Camera {
            position,
            rotation: [0.0, 0.0, heading.to_radians()],
            fov: 50.0,
            convention: Convention::default(),
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    /// A quad 4 x 2 m standing at `position`, its page facing the way `heading` turns north.
    fn quad(position: Vector, heading: f32) -> Quad {
        Quad {
            position,
            rotation: [0.0, 0.0, heading],
            width: 4.0,
            height: 2.0,
        }
    }

    #[test]
    fn rotations_turn_the_axes_as_the_game_does() {
        let [right, forward, up] = basis([0.0, 0.0, 0.0], false);
        assert_eq!(
            (right, forward, up),
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0])
        );
        // A heading of 90 faces west; pitched up 90, forward is up.
        let [_, west, _] = basis([0.0, 0.0, 90.0], false);
        assert!(close(west[0], -1.0) && close(west[1], 0.0));
        let [_, skyward, _] = basis([90.0, 0.0, 0.0], false);
        assert!(close(skyward[2], 1.0));
        // Radians read as radians.
        let [_, also_west, _] = basis([0.0, 0.0, std::f32::consts::FRAC_PI_2], true);
        assert!(close(also_west[0], -1.0));
        // Whatever the rotation, the axes stay square to each other and a metre long.
        let [r, f, u] = basis([20.0, 10.0, 135.0], false);
        for (a, b) in [(r, f), (f, u), (u, r)] {
            assert!(close(dot(a, b), 0.0));
        }
        for axis in [r, f, u] {
            assert!(close(dot(axis, axis), 1.0));
        }
    }

    #[test]
    fn a_point_straight_ahead_lands_in_the_middle_and_one_to_the_right_right_of_it() {
        let camera = camera([10.0, 20.0, 30.0], 0.0);
        let [x, y, z, w] = camera.clip([10.0, 40.0, 30.0], WIDE);
        assert!(close(x, 0.0) && close(y, 0.0) && close(w, 20.0) && z > 0.0 && z < w);
        assert_eq!(camera.screen([10.0, 40.0, 30.0], WIDE), Some((0.5, 0.5)));
        let (right, high) = camera.screen([12.0, 40.0, 31.0], WIDE).unwrap();
        assert!(right > 0.5 && high < 0.5);
        assert!(camera.screen([10.0, 0.0, 30.0], WIDE).is_none());
    }

    #[test]
    fn a_quad_is_drawn_from_its_front_near_enough_and_in_view_only() {
        let viewer = camera([0.0, 0.0, 0.0], 0.0);
        // Ten metres north, its page facing south: the viewer reads it.
        let facing = quad([0.0, 10.0, 0.0], 180.0);
        let clip = project(&viewer, &facing, WIDE).expect("in front and in view");
        // Its top left is up and to the left on the picture.
        assert!(clip[0][0] < 0.0 && clip[0][1] > 0.0);
        assert!(clip[3][0] > 0.0 && clip[3][1] < 0.0);
        // Its back, behind the camera, past the draw distance, off to one side: not drawn.
        assert!(project(&viewer, &quad([0.0, 10.0, 0.0], 0.0), WIDE).is_none());
        assert!(project(&viewer, &quad([0.0, -10.0, 0.0], 0.0), WIDE).is_none());
        let far = DRAW_DISTANCE + 10.0;
        assert!(project(&viewer, &quad([0.0, far, 0.0], 180.0), WIDE).is_none());
        assert!(project(&viewer, &quad([200.0, 10.0, 0.0], 180.0), WIDE).is_none());
    }

    #[test]
    fn a_quad_with_a_corner_behind_the_camera_is_still_drawn_for_the_gpu_to_clip() {
        // The viewer stands in the plane of a long wall that runs past them, looking along it
        // and slightly towards its face.
        let viewer = camera([0.0, 0.0, 0.0], -10.0);
        let wall = Quad {
            position: [1.0, 5.0, 0.0],
            rotation: [0.0, 0.0, 90.0],
            width: 20.0,
            height: 3.0,
        };
        let clip = project(&viewer, &wall, WIDE).expect("partly in view");
        assert!(clip.iter().any(|corner| corner[3] < 0.0));
        assert!(clip.iter().any(|corner| corner[3] > 0.0));
    }

    #[test]
    fn the_field_of_view_and_the_units_are_read_as_the_convention_says() {
        let mut seen = camera([0.0, 0.0, 0.0], 0.0);
        let point = [3.0, 10.0, 1.0];
        let vertical = seen.screen(point, WIDE).unwrap();
        seen.convention.horizontal_fov = true;
        let horizontal = seen.screen(point, WIDE).unwrap();
        // The same angle across is a narrower view: the point lands farther from the middle.
        assert!(horizontal.0 > vertical.0);
        seen.convention = Convention {
            radians: true,
            horizontal_fov: false,
        };
        seen.rotation = [0.0, 0.0, std::f32::consts::PI];
        assert!(seen.screen([0.0, -10.0, 0.0], WIDE).is_some());
    }
}
