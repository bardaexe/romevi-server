// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commits dc54648c and 7f158665:
// `mods/sixm/src/tumble.rs` (`made`, `remembered`, `Tumble`'s `steer`, `let_go`, `left`,
// `over`, `Work::frame` and the root's write of `pass`). Changed by the ROME VI contributors,
// 2026: the pose is given as values (bones' local turns) for the pose hooks to write; the
// whole body turns with the bone shared by the torso and the hips, written as its local turn
// and place; split into steps.

//! A roll's pose from its start: the body taken as it is, and each moment's turns.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use crate::pose::math::{conj, mul};
use crate::pose::sample::ROOT_PLACES;

use super::keys::{BACKWARD, SECONDS, fade, wrap};
use super::limbs::{Arm, Body, Leg, Pivot, place};
use super::rig::{Frame, Rig};
use super::torso::{Placed, Torso};
use super::vector::{Axes, Q, V, dot, rotate, smooth, sub};

/// How long a roll let go early takes to give the body back to the game, seconds.
pub(super) const LET_GO: f32 = 0.14;
/// A roll leads with its right side unless its way is this far (radians) to the left.
const LEAD_LEFT: f32 = 0.1;
/// The moment (seconds) whose frame is built at the start to see that the body can roll.
const TRIED_AT: f32 = 0.4;
/// The body's facing snaps to a whole turn between these moments of the roll (0 to 1).
const WHOLE_FROM: f32 = 0.16;
const WHOLE_TO: f32 = 0.74;

/// Limbs found on each rig before, by its print and whether they are legs: a rig whose limbs a
/// pose hides at the start (a held prop) uses them again.
#[derive(Debug, Default)]
pub struct Remembered(HashMap<(u32, bool), [Option<[usize; 3]>; 2]>);

impl Remembered {
    /// `found` where both were found (and kept for next time), else what was found before.
    pub(super) fn limbs(
        &mut self,
        print: u32,
        legs: bool,
        found: [Option<[usize; 3]>; 2],
        count: usize,
    ) -> [Option<[usize; 3]>; 2] {
        if found.iter().all(Option::is_some) {
            self.0.insert((print, legs), found);
            return found;
        }
        let before = self.0.get(&(print, legs)).copied().unwrap_or_default();
        std::array::from_fn(|i| {
            found[i]
                .or(before[i])
                .filter(|chain| chain.iter().all(|&bone| bone < count))
        })
    }
}

/// The bone the whole body turns with, and where it and its parent were at the start.
#[derive(Clone, Copy, Debug)]
struct Core {
    index: usize,
    start: (Q, V),
    parent: Option<(Q, V)>,
}

/// One moment of a roll, as the pose data takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Posed {
    /// Bones' local turns.
    pub turns: Vec<(usize, Q)>,
    /// The core bone's local place.
    pub place: (usize, V),
    /// How much of it goes over the game's own pose (0 to 1).
    pub weight: f32,
}

/// A roll's pose from its start.
pub struct Tumble {
    rig: Rig,
    core: Core,
    back: bool,
    right: bool,
    /// The way at the start, and now (radians from where the body faced).
    begun: f32,
    travel: f32,
    /// Where the body faces at the middle of the roll.
    goal: f32,
    /// The whole turns taken off the facing.
    whole: f32,
    /// When the roll was let go early (seconds in).
    let_go: Option<f32>,
}

/// The legs and arms of a body, each with its first joint's place.
type Limbs = ([(Leg, V); 2], [Option<(Arm, V)>; 2]);

fn limbs_of(
    body: &Body,
    torso: &Torso,
    axes: &Axes,
    print: u32,
    remembered: &mut Remembered,
) -> Result<Limbs, &'static str> {
    let count = body.bones.len();
    let at = |bone: usize| place(&body.bones[bone]);
    let legs = remembered.limbs(print, true, body.legs(torso.head, torso.spine, axes), count);
    let legs = legs.map(|chain| chain.and_then(|chain| Leg::of(chain, body.bones, body.parents)));
    let [Some(left), Some(right)] = legs else {
        return Err("legs");
    };
    let arms = remembered.limbs(
        print,
        false,
        body.arms(torso.head, torso.spine, axes),
        count,
    );
    let arms = arms.map(|chain| {
        chain.and_then(|chain| Some((Arm::of(chain, body.bones, body.parents)?, at(chain[0]))))
    });
    Ok((
        [(left, at(left.hip.index)), (right, at(right.hip.index))],
        arms,
    ))
}

fn core_of(body: &Body, torso: &Torso, legs: &[(Leg, V); 2]) -> Result<Core, &'static str> {
    let index = body
        .core([torso.spine, legs[0].0.hip.index, legs[1].0.hip.index])
        .ok_or("body root")?;
    // Its place goes in every pose the others are sent, and a stand-in takes it near its base.
    if body.known.driven(index) || index >= ROOT_PLACES {
        return Err("body root");
    }
    let placed = |bone: usize| (body.bones[bone].turn, place(&body.bones[bone]));
    Ok(Core {
        index,
        start: placed(index),
        parent: body.parents[index].map(placed),
    })
}

impl Tumble {
    /// A roll of `body` (its print `print`) along `travel` radians from where it faces, where
    /// the game has it as `placed`; why not, when it cannot roll.
    pub fn begin(
        body: &Body,
        torso: Torso,
        placed: &Placed,
        (print, travel): (u32, f32),
        remembered: &mut Remembered,
    ) -> Result<Tumble, &'static str> {
        let at = |bone: usize| place(&body.bones[bone]);
        let axes = body.level(&torso, placed).ok_or("body direction")?;
        let (legs, arms) = limbs_of(body, &torso, &axes, print, remembered)?;
        let core = core_of(body, &torso, &legs)?;
        let spine = Pivot::new(torso.spine, body.bones, body.parents).ok_or("torso rotation")?;
        let floor = placed
            .head_over_floor
            .map(|over| dot(at(torso.head), axes.up) - over);
        let mut rig = Rig::new(axes, at(torso.head), (spine, at(torso.spine)), legs, arms)
            .ok_or("body shape")?
            .stands_on(floor);
        rig.chin = body.chin(&torso);
        rig.toes = rig
            .legs
            .each_ref()
            .map(|(leg, _)| body.toes(leg.ankle?.index));
        let driven = rig.driven();
        let mut ends = driven.clone();
        ends.push(torso.head);
        rig.held = body.held(&ends, &driven, core.index);
        let back = travel.abs() > BACKWARD;
        let goal = wrap(if back { travel - PI } else { travel });
        let tumble = Tumble {
            rig,
            core,
            back,
            right: travel <= LEAD_LEFT,
            begun: travel,
            travel,
            goal,
            whole: 0.0,
            let_go: None,
        };
        tumble
            .rig
            .frame(TRIED_AT, (travel, goal), back, tumble.right)
            .ok_or("body shape")?;
        Ok(tumble)
    }

    /// The way now (radians from where the body faces): the body turns to follow.
    pub fn steer(&mut self, travel: f32) {
        self.travel += wrap(travel - self.travel);
    }

    /// Let the roll go `t` seconds in: the body goes back to the game's own pose.
    pub fn let_go(&mut self, t: f32) {
        self.let_go.get_or_insert(t);
    }

    /// Whether the roll is over `t` seconds in.
    pub fn over(&self, t: f32) -> bool {
        t >= SECONDS || self.let_go.is_some_and(|at| t >= at + LET_GO)
    }

    /// How much of the roll's pose shows `t` seconds in.
    fn weight(&self, t: f32) -> f32 {
        let left = self
            .let_go
            .map_or(1.0, |at| 1.0 - smooth((t - at) / LET_GO));
        fade(t) * left
    }

    fn frame(&mut self, t: f32) -> Option<Frame> {
        let t = self.let_go.map_or(t, |at| t.min(at));
        let goal = self.goal + self.travel - self.begun;
        if (WHOLE_FROM..WHOLE_TO).contains(&(t / SECONDS)) {
            self.whole = TAU * (goal / TAU).round();
        }
        self.rig
            .frame(t, (self.travel, goal - self.whole), self.back, self.right)
    }

    /// The pose `t` seconds in; none once over or when the body has no shape for it.
    pub fn pose(&mut self, t: f32) -> Option<Posed> {
        if self.over(t) {
            return None;
        }
        let frame = self.frame(t)?;
        let (start_turn, start_place) = self.core.start;
        let (turn, at) = (mul(frame.turn, start_turn), frame.moved(start_place));
        let (turn, at) = match self.core.parent {
            Some((parent_turn, parent_place)) => (
                mul(conj(parent_turn), turn),
                rotate(conj(parent_turn), sub(at, parent_place)),
            ),
            None => (turn, at),
        };
        let mut turns: Vec<(usize, Q)> = frame
            .joints
            .iter()
            .map(|joint| (joint.index, joint.target))
            .collect();
        turns.push((self.core.index, turn));
        Some(Posed {
            turns,
            place: (self.core.index, at),
            weight: self.weight(t),
        })
    }
}
