// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! A roll worked out on a made-up person: a rig of twenty bones, standing at the body's origin.

use super::keys::SECONDS;
use super::limbs::{Body, place};
use super::torso::Placed;
use super::tumble::LET_GO;
use super::vector::{self, Q, STILL, V, len, rotate, sub};
use super::*;
use crate::pose::bones::{Bones, STEPS_TO_KNOW};
use crate::pose::skeleton::Bone;

const HEAD: usize = 5;
const CORE: usize = 1;
/// Where the person is in the world.
const WORLD: V = [100.0, 200.0, 30.0];

/// Each bone's parent and place, standing.
#[rustfmt::skip]
const PERSON: [(Option<usize>, V); 20] = [
    (None, [0.0, 0.0, 0.0]),
    (Some(0), [0.0, 0.0, 1.0]),
    (Some(1), [0.0, 0.0, 1.1]),
    (Some(2), [0.0, 0.0, 1.25]),
    (Some(3), [0.0, 0.0, 1.6]),
    (Some(4), [0.0, 0.0, 1.75]),
    (Some(1), [-0.1, 0.0, 0.95]),
    (Some(6), [-0.1, 0.0, 0.5]),
    (Some(7), [-0.1, 0.0, 0.08]),
    (Some(8), [-0.1, 0.15, 0.0]),
    (Some(1), [0.1, 0.0, 0.95]),
    (Some(10), [0.1, 0.0, 0.5]),
    (Some(11), [0.1, 0.0, 0.08]),
    (Some(12), [0.1, 0.15, 0.0]),
    (Some(4), [-0.2, 0.0, 1.5]),
    (Some(14), [-0.2, 0.0, 1.2]),
    (Some(15), [-0.2, 0.0, 0.94]),
    (Some(4), [0.2, 0.0, 1.5]),
    (Some(17), [0.2, 0.0, 1.2]),
    (Some(18), [0.2, 0.0, 0.94]),
];

struct Person {
    bones: Vec<Bone>,
    parents: Vec<Option<usize>>,
    known: Bones,
}

fn person() -> Person {
    let bones = PERSON
        .iter()
        .map(|(_, [x, y, z])| Bone {
            turn: STILL,
            place: [*x, *y, *z, 0.0],
            scale: [1.0; 4],
        })
        .collect();
    let known = Bones::new(PERSON.len());
    let all = vec![true; PERSON.len()];
    for _ in 0..STEPS_TO_KNOW {
        known.step(&all, &all);
    }
    Person {
        bones,
        parents: PERSON.iter().map(|(parent, _)| *parent).collect(),
        known,
    }
}

impl Person {
    fn body(&self) -> Body<'_> {
        Body {
            bones: &self.bones,
            parents: &self.parents,
            known: &self.known,
        }
    }

    fn roll(&self, travel: f32) -> Result<Tumble, &'static str> {
        let body = self.body();
        let torso = body.torso(HEAD)?;
        let world = |bone: usize| vector::add(WORLD, place(&self.bones[bone]));
        let placed = Placed {
            head: world(torso.head),
            spine: world(torso.spine),
            guide: world(torso.guide),
            heading: 0.0,
            head_over_floor: Some(place(&self.bones[HEAD])[2]),
        };
        Tumble::begin(
            &body,
            torso,
            &placed,
            (1, travel),
            &mut Remembered::default(),
        )
    }
}

fn core_turn(posed: &Posed) -> Q {
    posed
        .turns
        .iter()
        .find(|(bone, _)| *bone == CORE)
        .unwrap()
        .1
}

fn apart(a: Q, b: Q) -> f32 {
    let cosine = (0..4).map(|k| a[k] * b[k]).sum::<f32>().abs().min(1.0);
    2.0 * cosine.acos()
}

#[test]
fn the_parts_are_found_by_their_lengths() {
    let person = person();
    let body = person.body();
    let torso = body.torso(HEAD).unwrap();
    assert_eq!(torso.spine, 2);
    let axes = vector::Axes::LEVEL;
    assert_eq!(
        body.legs(HEAD, torso.spine, &axes),
        [Some([6, 7, 8]), Some([10, 11, 12])]
    );
    assert_eq!(
        body.arms(HEAD, torso.spine, &axes),
        [Some([14, 15, 16]), Some([17, 18, 19])]
    );
    assert_eq!(body.core([torso.spine, 6, 10]), Some(CORE));
    assert!((len(body.toes(8).unwrap()) - 0.17).abs() < 0.01);
}

#[test]
fn a_roll_comes_in_and_goes_out_smoothly() {
    let mut roll = person().roll(0.0).unwrap();
    assert_eq!(roll.pose(0.0).unwrap().weight, 0.0);
    assert_eq!(roll.pose(0.5).unwrap().weight, 1.0);
    assert!(roll.pose(SECONDS).is_none());
}

#[test]
fn the_body_turns_over_once_toward_its_way() {
    let mut roll = person().roll(0.0).unwrap();
    let up = |roll: &mut Tumble, t: f32| rotate(core_turn(&roll.pose(t).unwrap()), [0.0, 0.0, 1.0]);
    assert!(up(&mut roll, 0.02)[2] > 0.95, "upright at the start");
    assert!(up(&mut roll, 0.15)[1] > 0.3, "the head goes forward first");
    assert!(up(&mut roll, 0.5)[2] < -0.3, "upside down in the middle");
    assert!(up(&mut roll, 0.98)[2] > 0.95, "upright at the end");
}

#[test]
fn the_body_stays_above_the_floor_and_never_jumps() {
    for travel in [0.0, 1.2, -2.8] {
        let mut roll = person().roll(travel).unwrap();
        let mut before: Option<Posed> = None;
        for step in 0..120 {
            let posed = roll.pose(step as f32 / 120.0).unwrap();
            assert!(
                posed.place.1[2] > 0.1,
                "{travel}: the middle is off the floor"
            );
            if let Some(before) = &before {
                for ((bone, a), (_, b)) in before.turns.iter().zip(&posed.turns) {
                    assert!(apart(*a, *b) < 0.3, "{travel}: bone {bone} at step {step}");
                }
                assert!(len(sub(before.place.1, posed.place.1)) < 0.1);
            }
            before = Some(posed);
        }
    }
}

#[test]
fn a_roll_let_go_gives_the_body_back() {
    let mut roll = person().roll(0.0).unwrap();
    roll.let_go(0.3);
    roll.let_go(0.35);
    let held = roll.pose(0.4).unwrap();
    assert!(held.weight > 0.0 && held.weight < 1.0);
    assert!(
        roll.pose(0.3 + LET_GO).is_none(),
        "let go at the first call"
    );
}

#[test]
fn a_body_without_legs_does_not_roll() {
    let mut person = person();
    for bone in 6..14 {
        person.parents[bone] = None;
    }
    assert_eq!(person.roll(0.0).err(), Some("legs"));
}

#[test]
fn limbs_found_once_are_used_again() {
    let mut remembered = Remembered::default();
    let found = [Some([6, 7, 8]), Some([10, 11, 12])];
    assert_eq!(remembered.limbs(1, true, found, 20), found);
    assert_eq!(
        remembered.limbs(1, true, [None, Some([10, 11, 12])], 20),
        found
    );
    assert_eq!(remembered.limbs(2, true, [None, None], 20), [None, None]);
    assert_eq!(
        remembered.limbs(1, true, [None, None], 8),
        [None, None],
        "a rig of fewer bones"
    );
}
