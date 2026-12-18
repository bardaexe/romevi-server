// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Areas apart from Lua: the shapes, and who comes in and goes out.
use super::*;

fn player(id: u64, coords: Option<[f32; 3]>) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: None,
        coords,
        dead: Some(false),
        admin: false,
        account: None,
        health: None,
    }
}

fn square() -> Shape {
    Shape::Polygon {
        corners: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
        floor: 0.0,
        ceiling: 5.0,
    }
}

#[test]
fn shapes_hold_their_inside_and_edge() {
    let sphere = Shape::Sphere {
        center: [1.0, 1.0, 1.0],
        radius: 2.0,
    };
    assert!(sphere.contains([1.0, 1.0, 3.0]));
    assert!(!sphere.contains([1.0, 1.0, 3.1]));

    // A box 4 wide (x), 10 long (y) and 2 high, turned a quarter to the west: its length now
    // runs east to west.
    let straight = Shape::turned_box([0.0, 0.0, 0.0], [4.0, 10.0, 2.0], 0.0);
    assert!(straight.contains([1.9, 4.9, 0.9]));
    assert!(!straight.contains([4.9, 1.9, 0.0]));
    let turned = Shape::turned_box([0.0, 0.0, 0.0], [4.0, 10.0, 2.0], 90.0);
    assert!(turned.contains([4.9, 1.9, 0.0]));
    assert!(turned.contains([-4.9, -1.9, 0.0]));
    assert!(!turned.contains([1.9, 4.9, 0.0]));
    assert!(!turned.contains([0.0, 0.0, 1.1]));

    let square = square();
    assert!(square.contains([5.0, 5.0, 2.0]));
    assert!(!square.contains([5.0, 5.0, 5.1]));
    assert!(!square.contains([11.0, 5.0, 2.0]));
    // A concave L: the notch is outside.
    let ell = Shape::Polygon {
        corners: vec![
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 4.0],
            [4.0, 4.0],
            [4.0, 10.0],
            [0.0, 10.0],
        ],
        floor: f32::NEG_INFINITY,
        ceiling: f32::INFINITY,
    };
    assert!(ell.contains([2.0, 8.0, -500.0]));
    assert!(ell.contains([8.0, 2.0, 900.0]));
    assert!(!ell.contains([8.0, 8.0, 0.0]));
}

#[test]
fn unusable_shapes_and_too_many_areas_are_refused() {
    let mut areas = Areas::default();
    for bad in [
        Shape::Sphere {
            center: [f32::NAN, 0.0, 0.0],
            radius: 1.0,
        },
        Shape::Sphere {
            center: [0.0; 3],
            radius: 0.0,
        },
        Shape::Sphere {
            center: [0.0; 3],
            radius: MAX_SIZE * 2.0,
        },
        Shape::turned_box([0.0; 3], [1.0, -1.0, 1.0], 0.0),
        Shape::Polygon {
            corners: vec![[0.0, 0.0], [1.0, 1.0]],
            floor: 0.0,
            ceiling: 1.0,
        },
        Shape::Polygon {
            corners: vec![[0.0, 0.0]; MAX_CORNERS + 1],
            floor: 0.0,
            ceiling: 1.0,
        },
        Shape::Polygon {
            corners: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            floor: 2.0,
            ceiling: 1.0,
        },
    ] {
        assert_eq!(areas.add(bad.clone()), None, "{bad:?}");
    }
    for _ in 0..MAX_AREAS {
        assert!(areas.add(square()).is_some());
    }
    assert_eq!(areas.add(square()), None);
    assert!(areas.remove(1));
    assert!(!areas.remove(1));
    assert_eq!(areas.add(square()), Some(MAX_AREAS as u64 + 1));
}

#[test]
fn players_cross_in_and_out_once_and_leaving_is_silent() {
    let mut areas = Areas::default();
    let room = areas.add(square()).unwrap();
    let ball = areas
        .add(Shape::Sphere {
            center: [100.0, 0.0, 0.0],
            radius: 5.0,
        })
        .unwrap();
    let inside = Some([5.0, 5.0, 1.0]);
    let list = |players: Vec<ScriptPlayer>| -> Arc<[ScriptPlayer]> { players.into() };

    let first = list(vec![player(1, inside), player(2, None)]);
    assert_eq!(
        areas.check(&first),
        vec![Crossing {
            area: room,
            player: 1,
            entered: true
        }]
    );
    // The same list again: nothing to check.
    assert!(areas.check(&first).is_empty());
    assert_eq!(areas.players(room), Some(vec![1]));
    assert_eq!(areas.contains(ball, [101.0, 0.0, 0.0]), Some(true));
    assert_eq!(areas.contains(99, [0.0; 3]), None);

    // Player 1 walks into the ball; player 2 gets a position inside the room.
    let moved = list(vec![player(1, Some([100.0, 1.0, 0.0])), player(2, inside)]);
    assert_eq!(
        areas.check(&moved),
        vec![
            Crossing {
                area: room,
                player: 1,
                entered: false
            },
            Crossing {
                area: room,
                player: 2,
                entered: true
            },
            Crossing {
                area: ball,
                player: 1,
                entered: true
            },
        ]
    );
    // Player 2 leaves the server: forgotten, no crossing. A new area sees player 1 at once.
    let left = list(vec![player(1, Some([100.0, 1.0, 0.0]))]);
    assert!(areas.check(&left).is_empty());
    assert_eq!(areas.players(room), Some(Vec::new()));
    let big = areas
        .add(Shape::Sphere {
            center: [100.0, 0.0, 0.0],
            radius: 50.0,
        })
        .unwrap();
    assert_eq!(
        areas.check(&left),
        vec![Crossing {
            area: big,
            player: 1,
            entered: true
        }]
    );
}
