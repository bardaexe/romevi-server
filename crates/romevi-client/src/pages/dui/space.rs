// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A quad in the world seen by the game's camera: the axes a rotation turns, where the quad's
//! corners land in clip space, and whether it is drawn at all. Plain arithmetic, no game.
//!
//! Rotations are as the game gives an entity's or the camera's (rotation order 2): pitch about
//! x, roll about y, heading about z, applied roll first, then pitch, then heading. Unturned, the
//! forward axis is north (+y), right is east (+x), up is +z.

use romevi_game::viewport::Eye;
use romevi_session::nui::dui::{DRAW_DISTANCE, Quad};

/// The nearest a corner may be in front of the camera before the GPU clips it, in metres.
pub(super) const NEAR: f32 = 0.05;
/// The farthest, in metres: well past [`DRAW_DISTANCE`], so a drawn quad is never cut there.
pub(super) const FAR: f32 = 10_000.0;
/// Two views closer than this (in metres, and the cosine between their ways) are nearly the same.
const SAME_PLACE: f32 = 0.5;
const SAME_WAY: f32 = 0.999;

/// A page is seen from its edge, and not its front, when the camera is less than this in front of it
/// (in metres), or a ray comes less than this nearer to it in a metre.
const EDGE_ON: f32 = 1e-4;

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
    /// What it sees, for a picture `aspect` wide for each unit high.
    pub(crate) fn view(&self, aspect: f32) -> View {
        let [right, forward, up] = basis(self.rotation, self.convention.radians);
        let half = (self.fov.to_radians() / 2.0).tan();
        View {
            position: self.position,
            right,
            forward,
            up,
            half: if self.convention.horizontal_fov {
                [half, half / aspect]
            } else {
                [half * aspect, half]
            },
        }
    }
}

/// Where a picture of the world is seen from, and how much of it the picture holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    pub(crate) position: Vector,
    pub(crate) right: Vector,
    pub(crate) forward: Vector,
    pub(crate) up: Vector,
    /// How many metres to the side, and up, the edge of the picture is a metre ahead.
    pub(crate) half: [f32; 2],
}

impl From<&Eye> for View {
    /// What the game's own camera of a frame sees.
    fn from(eye: &Eye) -> Self {
        Self {
            position: eye.position,
            right: eye.right,
            forward: eye.forward,
            up: eye.up,
            half: eye.half,
        }
    }
}

impl View {
    /// `point` in clip space (x, y, z, w); w is how far ahead of the camera it is, in metres.
    pub(crate) fn clip(&self, point: Vector) -> [f32; 4] {
        let offset = sub(point, self.position);
        let ahead = dot(offset, self.forward);
        [
            dot(offset, self.right) / self.half[0],
            dot(offset, self.up) / self.half[1],
            (ahead - NEAR) * FAR / (FAR - NEAR),
            ahead,
        ]
    }

    /// Whether `other` sees the world from nearly the same place, the same way.
    pub(crate) fn is_near(&self, other: &View) -> bool {
        let moved = sub(self.position, other.position);
        dot(moved, moved) < SAME_PLACE * SAME_PLACE && dot(self.forward, other.forward) > SAME_WAY
    }

    /// Where `point` shows on the screen, from 0 to 1 from the top left, as the game's
    /// `GET_SCREEN_COORD_FROM_WORLD_COORD` says it; none behind the camera.
    pub(crate) fn screen(&self, point: Vector) -> Option<(f32, f32)> {
        let [x, y, _, w] = self.clip(point);
        (w > NEAR).then(|| ((x / w + 1.0) / 2.0, (1.0 - y / w) / 2.0))
    }
}

impl View {
    /// The way from the camera through a point of the picture (`share` of it from its left and
    /// its top, from 0 to 1): the undoing of [`View::screen`], a metre ahead.
    fn towards(&self, share: (f32, f32)) -> Vector {
        let aside = (share.0 * 2.0 - 1.0) * self.half[0];
        let high = (1.0 - share.1 * 2.0) * self.half[1];
        along(along(self.forward, self.right, aside), self.up, high)
    }
}

/// Where the ray from the camera through a point of the picture meets the plane of a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hit {
    /// How far ahead of the camera, in metres.
    pub(crate) ahead: f32,
    /// Where on the page, as shares of its width from its left and of its height from its top:
    /// from 0 to 1 on it, past that beside it.
    pub(crate) at: (f32, f32),
}

impl Hit {
    /// Whether it is on the page, and not beside it.
    pub(crate) fn is_on(&self) -> bool {
        (0.0..=1.0).contains(&self.at.0) && (0.0..=1.0).contains(&self.at.1)
    }
}

/// Where a point of the picture (`share` of it from its left and its top) is on the page on
/// `quad`. None when only the page's back is seen, or the ray does not meet its plane ahead of the
/// camera.
pub(crate) fn hit(view: &View, quad: &Quad, share: (f32, f32)) -> Option<Hit> {
    let [right, facing, up] = basis(quad.rotation, false);
    let way = view.towards(share);
    // How far in front of the page the camera is, and how fast the ray comes nearer to it.
    let (before, nearing) = (
        dot(sub(view.position, quad.position), facing),
        -dot(way, facing),
    );
    if before <= EDGE_ON || nearing <= EDGE_ON {
        return None;
    }
    let ahead = before / nearing;
    if !ahead.is_finite() || ahead < NEAR {
        return None;
    }
    let offset = sub(along(view.position, way, ahead), quad.position);
    Some(Hit {
        ahead,
        // Read from the front, the page's right is the quad's left ([`corners`]).
        at: (
            0.5 - dot(offset, right) / quad.width,
            0.5 - dot(offset, up) / quad.height,
        ),
    })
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
pub(crate) fn project(camera: &View, quad: &Quad) -> Option<[[f32; 4]; 4]> {
    let (points, facing) = corners(quad);
    // Its back is not drawn.
    if dot(sub(camera.position, quad.position), facing) <= 0.0 {
        return None;
    }
    if distance(quad, camera.position) > DRAW_DISTANCE {
        return None;
    }
    let clip = points.map(|point| camera.clip(point));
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

/// How much wider and higher than the picture [`nearly_shows`] looks.
const AROUND: f32 = 1.5;

/// Whether [`project`] shows `quad`, or would with the camera turned a little.
pub(super) fn nearly_shows(camera: &View, quad: &Quad) -> bool {
    let wider = View {
        half: camera.half.map(|half| half * AROUND),
        ..*camera
    };
    project(&wider, quad).is_some()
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

    /// The page's own corners and middle, as shares of it.
    const PLACES: [(f32, f32); 6] = [
        (0.0, 0.0),
        (1.0, 0.0),
        (0.0, 1.0),
        (1.0, 1.0),
        (0.5, 0.5),
        (0.2, 0.7),
    ];

    /// Where `at` of the page on `quad` is in the world, from where its corners are drawn.
    fn place(quad: &Quad, at: (f32, f32)) -> Vector {
        let ([top_left, top_right, bottom_left, _], _) = corners(quad);
        let across = along(top_left, sub(top_right, top_left), at.0);
        along(across, sub(bottom_left, top_left), at.1)
    }

    #[test]
    fn a_point_of_the_picture_finds_the_spot_of_the_page_that_is_drawn_there() {
        // Straight on, from the side, from below, the page leaning and rolled, the camera too.
        let page = |rotation| Quad {
            position: [3.0, 10.0, 2.0],
            rotation,
            width: 3.2,
            height: 1.8,
        };
        let looks = |position, rotation: Vector| Camera {
            position,
            rotation: rotation.map(f32::to_radians),
            fov: 50.0,
            convention: Convention::default(),
        };
        let cases = [
            (page([0.0, 0.0, 180.0]), looks([3.0, 5.0, 2.0], [0.0; 3])),
            (
                page([0.0, 0.0, 130.0]),
                looks([-2.0, 4.0, 1.0], [5.0, 0.0, -40.0]),
            ),
            (
                page([-35.0, 20.0, 200.0]),
                looks([4.0, 4.0, 0.5], [15.0, 10.0, 8.0]),
            ),
        ];
        for (quad, camera) in cases {
            let view = camera.view(WIDE);
            for at in PLACES {
                let shown = view.screen(place(&quad, at)).unwrap();
                let hit = hit(&view, &quad, shown).unwrap();
                assert!(
                    (hit.at.0 - at.0).abs() < 1e-3 && (hit.at.1 - at.1).abs() < 1e-3,
                    "{at:?} came back as {hit:?}"
                );
            }
        }
    }

    #[test]
    fn beside_the_page_behind_it_and_behind_the_camera_nothing_is_on_it() {
        const MIDDLE: (f32, f32) = (0.5, 0.5);
        let view = camera([0.0, 0.0, 0.0], 0.0).view(WIDE);
        let front = quad([0.0, 5.0, 0.0], 180.0);
        let on = hit(&view, &front, MIDDLE).unwrap();
        assert!(on.is_on() && close(on.ahead, 5.0) && close(on.at.0, 0.5));
        // Beside it, the place is still told: a drag goes on there.
        let beside = hit(&view, &front, (0.99, 0.5)).unwrap();
        assert!(!beside.is_on() && beside.at.0 > 1.0 && close(beside.at.1, 0.5));
        // Its back is not drawn; the page of a second one, turned half around, is read there.
        assert_eq!(hit(&view, &quad([0.0, 5.0, 0.0], 0.0), MIDDLE), None);
        // Behind the camera, whichever way it faces.
        for heading in [0.0, 180.0] {
            let behind = quad([0.0, -5.0, 0.0], heading);
            assert!(hit(&view, &behind, MIDDLE).is_none(), "{heading}");
        }
        // Seen exactly from its edge.
        assert_eq!(hit(&view, &quad([0.0, 5.0, 0.0], 90.0), MIDDLE), None);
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
        let camera = camera([10.0, 20.0, 30.0], 0.0).view(WIDE);
        let [x, y, z, w] = camera.clip([10.0, 40.0, 30.0]);
        assert!(close(x, 0.0) && close(y, 0.0) && close(w, 20.0) && z > 0.0 && z < w);
        assert_eq!(camera.screen([10.0, 40.0, 30.0]), Some((0.5, 0.5)));
        let (right, high) = camera.screen([12.0, 40.0, 31.0]).unwrap();
        assert!(right > 0.5 && high < 0.5);
        assert!(camera.screen([10.0, 0.0, 30.0]).is_none());
    }

    #[test]
    fn a_quad_is_drawn_from_its_front_near_enough_and_in_view_only() {
        let viewer = camera([0.0, 0.0, 0.0], 0.0).view(WIDE);
        // Ten metres north, its page facing south: the viewer reads it.
        let facing = quad([0.0, 10.0, 0.0], 180.0);
        let clip = project(&viewer, &facing).expect("in front and in view");
        // Its top left is up and to the left on the picture.
        assert!(clip[0][0] < 0.0 && clip[0][1] > 0.0);
        assert!(clip[3][0] > 0.0 && clip[3][1] < 0.0);
        // Its back, behind the camera, past the draw distance, off to one side: not drawn.
        assert!(project(&viewer, &quad([0.0, 10.0, 0.0], 0.0)).is_none());
        assert!(project(&viewer, &quad([0.0, -10.0, 0.0], 0.0)).is_none());
        let far = DRAW_DISTANCE + 10.0;
        assert!(project(&viewer, &quad([0.0, far, 0.0], 180.0)).is_none());
        assert!(project(&viewer, &quad([200.0, 10.0, 0.0], 180.0)).is_none());
    }

    #[test]
    fn a_quad_with_a_corner_behind_the_camera_is_still_drawn_for_the_gpu_to_clip() {
        // The viewer stands in the plane of a long wall that runs past them, looking along it
        // and slightly towards its face.
        let viewer = camera([0.0, 0.0, 0.0], -10.0).view(WIDE);
        let wall = Quad {
            position: [1.0, 5.0, 0.0],
            rotation: [0.0, 0.0, 90.0],
            width: 20.0,
            height: 3.0,
        };
        let clip = project(&viewer, &wall).expect("partly in view");
        assert!(clip.iter().any(|corner| corner[3] < 0.0));
        assert!(clip.iter().any(|corner| corner[3] > 0.0));
    }

    #[test]
    fn the_field_of_view_and_the_units_are_read_as_the_convention_says() {
        let mut seen = camera([0.0, 0.0, 0.0], 0.0);
        let point = [3.0, 10.0, 1.0];
        let vertical = seen.view(WIDE).screen(point).unwrap();
        seen.convention.horizontal_fov = true;
        let horizontal = seen.view(WIDE).screen(point).unwrap();
        // The same angle across is a narrower view: the point lands farther from the middle.
        assert!(horizontal.0 > vertical.0);
        seen.convention = Convention {
            radians: true,
            horizontal_fov: false,
        };
        seen.rotation = [0.0, 0.0, std::f32::consts::PI];
        assert!(seen.view(WIDE).screen([0.0, -10.0, 0.0]).is_some());
    }

    /// The camera of the running game, as its viewport record and its natives gave it at once:
    /// the record's axes are the ones the rotation in radians makes.
    #[test]
    fn the_games_record_and_its_natives_see_the_same() {
        let eye = Eye {
            position: [-2778.09, -2914.89, 12.8291],
            right: [0.999_872, 0.015_994_1, 0.0],
            up: [-0.001_185_27, 0.074_095_9, 0.997_25],
            forward: [-0.015_950_2, 0.997_123, -0.074_105_4],
            half: [1.0 / 1.21875, 1.0 / 2.166_67],
            jitter: [0.000_735_522, 0.001_164],
            near: 0.05,
            far: 10_000.0,
            size: [1280, 720],
        };
        let natives = Camera {
            position: eye.position,
            rotation: [-0.074_173_4, 0.0, 0.015_994_8],
            fov: 49.5503,
            convention: Convention::default(),
        };
        let (record, natives) = (View::from(&eye), natives.view(WIDE));
        for point in [[-2776.0, -2900.0, 13.0], [-2784.0, -2890.0, 9.0]] {
            let (a, b) = (
                record.screen(point).unwrap(),
                natives.screen(point).unwrap(),
            );
            assert!(close(a.0, b.0) && close(a.1, b.1), "{a:?} {b:?}");
        }
        assert!(record.is_near(&natives));
        assert!(!record.is_near(&View {
            position: [0.0; 3],
            ..record
        }));
        assert!(!record.is_near(&View {
            forward: record.right,
            ..record
        }));
    }
}
