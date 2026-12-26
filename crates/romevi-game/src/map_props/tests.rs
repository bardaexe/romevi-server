// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// The rows of an entity turned by `rotation` (degrees), built as the game's rotation order 2
/// does: the columns of Rz(heading) * Rx(pitch) * Ry(roll).
fn turned(rotation: [f32; 3]) -> [[f32; 3]; 3] {
    let [pitch, roll, heading] = rotation.map(f32::to_radians);
    let (sin_pitch, cos_pitch) = pitch.sin_cos();
    let (sin_roll, cos_roll) = roll.sin_cos();
    let (sin_heading, cos_heading) = heading.sin_cos();
    [
        [
            cos_heading * cos_roll - sin_heading * sin_pitch * sin_roll,
            sin_heading * cos_roll + cos_heading * sin_pitch * sin_roll,
            -cos_pitch * sin_roll,
        ],
        [-sin_heading * cos_pitch, cos_heading * cos_pitch, sin_pitch],
        [
            cos_heading * sin_roll + sin_heading * sin_pitch * cos_roll,
            sin_heading * sin_roll - cos_heading * sin_pitch * cos_roll,
            cos_pitch * cos_roll,
        ],
    ]
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|index| (a[index] - b[index]).abs() < 0.01)
}

#[test]
fn a_rotation_is_read_back_as_its_pitch_roll_and_heading() {
    for rotation in [
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 90.0],
        [0.0, 0.0, -135.0],
        [10.0, 0.0, 45.0],
        [-30.0, 20.0, 170.0],
        [5.0, -60.0, -10.0],
    ] {
        let read = rotation_of(turned(rotation)).expect("a rotation");
        assert!(close(read, rotation), "{rotation:?} read as {read:?}");
    }
    // Straight up: the heading and the roll are one turn; the roll is taken as 0.
    let up = rotation_of(turned([90.0, 0.0, 30.0])).expect("a rotation");
    assert!(close(up, [90.0, 0.0, 30.0]), "{up:?}");
}

#[test]
fn rows_that_are_no_rotation_give_none() {
    let level = turned([0.0, 0.0, 0.0]);
    // Scaled.
    let scaled = level.map(|row| row.map(|value| value * 2.0));
    assert_eq!(rotation_of(scaled), None);
    // Skewed: the forward row leans towards the right row.
    let mut skewed = level;
    skewed[1] = [0.3, 0.954, 0.0];
    assert_eq!(rotation_of(skewed), None);
    // Mirrored: up the wrong way round.
    let mut mirrored = level;
    mirrored[2] = [0.0, 0.0, -1.0];
    assert_eq!(rotation_of(mirrored), None);
    // Not numbers, or nothing at all.
    let mut broken = level;
    broken[0][0] = f32::NAN;
    assert_eq!(rotation_of(broken), None);
    assert_eq!(rotation_of([[0.0; 3]; 3]), None);
}

#[test]
fn only_the_models_asked_for_within_the_radius_come_nearest_first() {
    let here = [100.0, 200.0, 30.0];
    let found = [
        Found {
            model: 7,
            place: [104.0, 200.0, 30.0],
            axes: None,
        },
        Found {
            model: 7,
            place: [101.0, 200.0, 30.0],
            axes: Some(turned([0.0, 0.0, 90.0])),
        },
        Found {
            model: 8,
            place: [100.5, 200.0, 30.0],
            axes: None,
        },
        Found {
            model: 7,
            place: [140.0, 200.0, 30.0],
            axes: None,
        },
        Found {
            model: 9,
            place: [102.0, 200.0, 30.0],
            axes: None,
        },
        Found {
            model: 7,
            place: [f32::NAN, 200.0, 30.0],
            axes: None,
        },
    ];
    let props = nearest(&found, here, 10.0, &[7, 9], 64);
    assert_eq!(
        props
            .iter()
            .map(|prop| (prop.model, prop.distance))
            .collect::<Vec<_>>(),
        [(7, 1.0), (9, 2.0), (7, 4.0)]
    );
    assert!(close(props[0].rotation.expect("turned"), [0.0, 0.0, 90.0]));
    assert_eq!(props[1].rotation, None);
    // At most as many as asked for.
    assert_eq!(nearest(&found, here, 10.0, &[7, 9], 1).len(), 1);
    assert!(nearest(&found, here, 10.0, &[], 64).is_empty());
}

#[test]
fn a_prop_found_twice_is_told_once_with_the_rotation_one_of_them_has() {
    let here = [0.0, 0.0, 0.0];
    let found = [
        Found {
            model: 7,
            place: [3.0, 0.0, 0.0],
            axes: None,
        },
        Found {
            model: 7,
            place: [3.01, 0.0, 0.0],
            axes: Some(turned([0.0, 0.0, -90.0])),
        },
        // The same place, another model: another prop.
        Found {
            model: 8,
            place: [3.0, 0.0, 0.0],
            axes: None,
        },
    ];
    let props = nearest(&found, here, 5.0, &[7, 8], 64);
    assert_eq!(props.len(), 2);
    assert!(close(
        props
            .iter()
            .find(|prop| prop.model == 7)
            .unwrap()
            .rotation
            .unwrap(),
        [0.0, 0.0, -90.0]
    ));
}
