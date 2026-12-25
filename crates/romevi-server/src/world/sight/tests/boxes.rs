// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::{scene, wall};
use crate::world::sight::boxes::{
    MAX_MADE, MAX_NAME, MAX_PER_RESOURCE, Occluder, Occluders, Refused,
};
use crate::world::sight::scene::TILE;

/// A 2 m cube at the origin, turned by `heading` degrees.
fn cube(heading: f32) -> Occluder {
    Occluder {
        center: [0.0, 0.0, 0.0],
        size: [2.0, 2.0, 2.0],
        heading,
        bucket: None,
    }
}

#[test]
fn a_ray_through_any_face_is_blocked_and_one_beside_is_not() {
    let cube = cube(0.0);
    for axis in 0..3 {
        let mut from = [0.0; 3];
        let mut to = [0.0; 3];
        from[axis] = -5.0;
        to[axis] = 5.0;
        assert!(cube.blocks(from, to), "through axis {axis}");
        assert!(cube.blocks(to, from), "back through axis {axis}");
        // The same ray 1.1 m to the side passes it.
        let side = (axis + 1) % 3;
        from[side] = 1.1;
        to[side] = 1.1;
        assert!(!cube.blocks(from, to), "beside axis {axis}");
    }
    // Along an edge's outside, and a ray that stops short.
    assert!(!cube.blocks([-5.0, 1.01, 1.01], [5.0, 1.01, 1.01]));
    assert!(!cube.blocks([-5.0, 0.0, 0.0], [-1.5, 0.0, 0.0]));
    // Diagonally through a corner.
    assert!(cube.blocks([-5.0, -5.0, 0.0], [5.0, 5.0, 0.0]));
}

#[test]
fn the_heading_turns_the_box() {
    // A thin wall 10 m long along x; turned 90 degrees it stands along y.
    let along_x = Occluder {
        center: [0.0, 0.0, 0.0],
        size: [10.0, 0.2, 4.0],
        heading: 0.0,
        bucket: None,
    };
    let along_y = Occluder {
        heading: 90.0,
        ..along_x
    };
    // A ray along y at x = 4 crosses the first and passes the second.
    assert!(along_x.blocks([4.0, -5.0, 0.0], [4.0, 5.0, 0.0]));
    assert!(!along_y.blocks([4.0, -5.0, 0.0], [4.0, 5.0, 0.0]));
    // A ray along x at y = 4 the other way round.
    assert!(along_y.blocks([-5.0, 4.0, 0.0], [5.0, 4.0, 0.0]));
    assert!(!along_x.blocks([-5.0, 4.0, 0.0], [5.0, 4.0, 0.0]));
    // At 45 degrees, its footprint reaches the diagonal.
    let turned = Occluder {
        heading: 45.0,
        ..along_x
    };
    let (low, high) = turned.footprint();
    assert!((high[0] - 3.6062).abs() < 0.01 && (low[1] + 3.6062).abs() < 0.01);
    assert!(turned.blocks([-3.0, 3.0, 0.0], [3.0, -3.0, 0.0]));
}

#[test]
fn a_ray_from_inside_a_box_is_not_blocked_by_it() {
    // On doubt, show: a player standing in a box's corner is not hidden by it.
    let cube = cube(30.0);
    assert!(!cube.blocks([0.5, 0.5, 0.0], [10.0, 0.0, 0.0]));
    assert!(!cube.blocks([10.0, 0.0, 0.0], [0.5, 0.5, 0.0]));
}

#[test]
fn the_scene_finds_boxes_across_tiles_and_in_their_bucket() {
    // A wall across the edge of two tiles, and one in bucket 3 only.
    let edge = TILE;
    let across = wall(edge, (-50.0, 50.0));
    let only_three = Occluder {
        bucket: Some(3),
        ..wall(edge + 300.0, (-50.0, 50.0))
    };
    let scene = scene(&[across, only_three]);
    assert_eq!(scene.boxes(), 2);
    assert!(scene.blocked(0, [edge - 20.0, 0.0, 0.0], [edge + 20.0, 0.0, 0.0]));
    assert!(scene.blocked(7, [edge - 20.0, 0.0, 0.0], [edge + 20.0, 0.0, 0.0]));
    let far = [edge + 280.0, 0.0, 0.0];
    let farther = [edge + 320.0, 0.0, 0.0];
    assert!(!scene.blocked(0, far, farther));
    assert!(scene.blocked(3, far, farther));
    // A long ray over many tiles still meets the wall.
    assert!(scene.blocked(0, [-1000.0, 10.0, 0.0], [1000.0, 10.0, 0.0]));
}

#[test]
fn boxes_are_named_and_made_within_their_limits_and_go_with_their_resource() {
    let mut occluders = Occluders::default();
    let box_ = cube(0.0);
    occluders.name("gate", box_).unwrap();
    occluders.name("gate", cube(10.0)).unwrap();
    assert_eq!(occluders.counts(), (1, 0));
    assert_eq!(occluders.name("", box_), Err(Refused::Name));
    assert_eq!(
        occluders.name(&"x".repeat(MAX_NAME + 1), box_),
        Err(Refused::Name)
    );
    let flat = Occluder {
        size: [1.0, 0.0, 1.0],
        ..box_
    };
    assert_eq!(occluders.name("flat", flat), Err(Refused::Shape));
    let lost = Occluder {
        center: [f32::NAN, 0.0, 0.0],
        ..box_
    };
    assert_eq!(occluders.make("race", lost), Err(Refused::Shape));
    let id = occluders.make("race", box_).unwrap();
    assert_eq!(occluders.get("race", id), Some(box_));
    assert_eq!(occluders.get("other", id), None);
    assert!(!occluders.remove("other", id));
    for _ in 1..MAX_PER_RESOURCE {
        occluders.make("race", box_).unwrap();
    }
    assert_eq!(occluders.make("race", box_), Err(Refused::Limit));
    assert!(occluders.make("other", box_).is_ok());
    assert!(occluders.stopped("race"));
    assert_eq!(occluders.counts(), (1, 1));
    assert!(occluders.unname("gate"));
    assert!(!occluders.unname("gate"));
}

#[test]
fn all_resources_together_make_at_most_the_total_and_a_stopped_one_gives_its_room_back() {
    let mut occluders = Occluders::default();
    let box_ = cube(0.0);
    occluders.name("gate", box_).unwrap();
    let full = MAX_MADE / MAX_PER_RESOURCE;
    for resource in 0..full {
        for _ in 0..MAX_PER_RESOURCE {
            occluders.make(&resource.to_string(), box_).unwrap();
        }
    }
    assert_eq!(occluders.counts(), (1, MAX_MADE));
    // A resource with none of its own finds no room; the named boxes count apart.
    assert_eq!(occluders.make("late", box_), Err(Refused::Full));
    occluders.name("door", box_).unwrap();
    // A box taken away, or a resource stopped, makes room; boxes kept are never taken back.
    let first = occluders.ids("0")[0];
    assert!(occluders.remove("0", first));
    assert!(occluders.make("late", box_).is_ok());
    assert_eq!(occluders.make("late", box_), Err(Refused::Full));
    assert!(occluders.stopped("1"));
    assert_eq!(occluders.counts(), (2, MAX_MADE - MAX_PER_RESOURCE));
    for _ in 1..MAX_PER_RESOURCE {
        occluders.make("late", box_).unwrap();
    }
    assert_eq!(occluders.make("late", box_), Err(Refused::Limit));
    assert_eq!(occluders.ids("2").len(), MAX_PER_RESOURCE);
}
