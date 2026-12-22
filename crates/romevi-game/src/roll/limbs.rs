// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 7f158665:
// `mods/sixm/src/gesture_pose.rs` (`Joint`, `Pivot`, `Arm::aim`, `Arm::bend`, `Leg`,
// `find_legs`, `wrist_candidates`) and `mods/sixm/src/tumble.rs` (`arm_of`, `find_arms`,
// `leg_of`, `toes_of`), as the combat roll of commit dc54648c finds a body's limbs. Changed by
// the ROME VI contributors, 2026: the arms are chosen by their lengths alone (no palm); the
// bounds are named constants; split into steps.

//! A body's arms and legs, found in any rig by their lengths and where they hang: never by a
//! bone's number, which differs between rigs.

use crate::pose::bones::Bones;
use crate::pose::math::{conj, mul};
use crate::pose::skeleton::Bone;

use super::vector::{Axes, Q, V, arc, dot, len, local_change, rotate, solve, sub, valid};

/// The longest chain of parents walked from a bone.
const MOST_HOPS: usize = 32;
/// A leg's joint is at least this far (metres) from the one below it.
const LEG_JOINT: f32 = 0.20;
/// A hip is this far to the side of the spine (metres).
const HIP_SIDE: std::ops::Range<f32> = 0.035..0.24;
/// A hip is this far from the head.
const HIP_TO_HEAD: std::ops::Range<f32> = 0.56..1.1;
/// A thigh and a shin are each this long.
const LEG_SEGMENT: std::ops::Range<f32> = 0.28..0.58;
/// A shin's usual length: the nearest wins.
const SHIN: f32 = 0.43;
/// What an ankle the game does not animate costs a leg's choice.
const STILL_ANKLE: f32 = 0.12;
/// An arm's joint is at least this far from the one below it.
const ARM_JOINT: f32 = 0.15;
/// An upper arm and a forearm are this long.
const UPPER_ARM: std::ops::Range<f32> = 0.18..0.43;
const FOREARM: std::ops::Range<f32> = 0.16..0.39;
/// Their usual lengths: the nearest win.
const UPPER_ARM_USUAL: f32 = 0.30;
const FOREARM_USUAL: f32 = 0.26;
/// A shoulder is this far from the head...
const SHOULDER_TO_HEAD: std::ops::Range<f32> = 0.10..0.55;
/// ...and at least this far to one side of it.
const SHOULDER_SIDE: f32 = 0.04;
/// A foot's toes are this far from its ankle.
const TOES: std::ops::Range<f32> = 0.08..0.26;
/// The longest chain walked from an ankle to its toes.
const TOE_HOPS: usize = 12;

/// The parents above `bone`, nearest first.
pub fn above(parents: &[Option<usize>], bone: usize) -> impl Iterator<Item = usize> + '_ {
    std::iter::successors(parents[bone], |&up| parents[up]).take(MOST_HOPS)
}

/// A bone's local turn to write: what the game had at the start, and what the roll wants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub index: usize,
    pub base: Q,
    pub target: Q,
}

/// A bone the roll turns, with its own and its parent's turns at the start.
#[derive(Clone, Copy, Debug)]
pub struct Pivot {
    pub index: usize,
    parent: Q,
    rotation: Q,
}

impl Pivot {
    /// Bone `index` of a body; none for a root or a bone whose turns are none.
    pub fn new(index: usize, bones: &[Bone], parents: &[Option<usize>]) -> Option<Self> {
        let parent = bones[parents[index]?].turn;
        let rotation = bones[index].turn;
        (valid(parent) && valid(rotation)).then_some(Self {
            index,
            parent,
            rotation,
        })
    }

    /// The joint that makes `change` (in the body's space) to this bone.
    pub fn turned(self, change: Q) -> Joint {
        Joint {
            index: self.index,
            base: mul(conj(self.parent), self.rotation),
            target: local_change(self.parent, change, self.rotation),
        }
    }
}

/// A bone's place in the body's space.
pub fn place(bone: &Bone) -> V {
    bone.at()
}

/// An arm: the shoulder and elbow the roll turns, and the two segments.
#[derive(Clone, Copy, Debug)]
pub struct Arm {
    pub shoulder: Pivot,
    pub elbow: Pivot,
    pub upper: V,
    pub lower: V,
}

impl Arm {
    /// The arm of `[shoulder, elbow, wrist]`.
    pub fn of(
        [shoulder, elbow, wrist]: [usize; 3],
        bones: &[Bone],
        parents: &[Option<usize>],
    ) -> Option<Self> {
        let at = |bone: usize| place(&bones[bone]);
        Some(Arm {
            shoulder: Pivot::new(shoulder, bones, parents)?,
            elbow: Pivot::new(elbow, bones, parents)?,
            upper: sub(at(elbow), at(shoulder)),
            lower: sub(at(wrist), at(elbow)),
        })
    }

    /// The two joints that put the hand at `target` (from the shoulder, in `axes`), the elbow
    /// toward `pole`, under a parent turned `parent_turn` since the start.
    pub fn aim(&self, axes: &Axes, target: V, pole: V, parent_turn: Q) -> Option<[Joint; 2]> {
        let (elbow, wrist) = solve(len(self.upper), len(self.lower), target, pole)?;
        // The shoulders inherit the lean: it is undone so the hands go where aimed.
        let relative = |v: V| rotate(conj(parent_turn), axes.map(v));
        let bend = arc(self.upper, relative(elbow))?;
        let lower = arc(rotate(bend, self.lower), relative(sub(wrist, elbow)))?;
        let elbow_change = mul(mul(conj(bend), lower), bend);
        Some([self.shoulder.turned(bend), self.elbow.turned(elbow_change)])
    }
}

/// A leg: the hip, knee and ankle the roll turns, and the two segments.
#[derive(Clone, Copy, Debug)]
pub struct Leg {
    pub hip: Pivot,
    pub knee: Pivot,
    pub ankle: Option<Pivot>,
    pub upper: V,
    pub lower: V,
}

impl Leg {
    /// The leg of `[hip, knee, ankle]`.
    pub fn of(
        [hip, knee, ankle]: [usize; 3],
        bones: &[Bone],
        parents: &[Option<usize>],
    ) -> Option<Self> {
        let at = |bone: usize| place(&bones[bone]);
        Some(Leg {
            hip: Pivot::new(hip, bones, parents)?,
            knee: Pivot::new(knee, bones, parents)?,
            ankle: Pivot::new(ankle, bones, parents),
            upper: sub(at(knee), at(hip)),
            lower: sub(at(ankle), at(knee)),
        })
    }

    /// Its bones' numbers, ankle last.
    pub fn chain(&self) -> Option<[usize; 3]> {
        Some([self.hip.index, self.knee.index, self.ankle?.index])
    }
}

/// What a body is found from: its bones in its space at the start, their parents, and which
/// of them the game animates.
pub struct Body<'a> {
    pub bones: &'a [Bone],
    pub parents: &'a [Option<usize>],
    pub known: &'a Bones,
}

impl Body<'_> {
    fn at(&self, bone: usize) -> V {
        place(&self.bones[bone])
    }

    /// The nearest animated bone above `bone` at least `far` from it.
    fn joint_above(&self, bone: usize, far: f32) -> Option<usize> {
        above(self.parents, bone)
            .find(|&up| self.known.animated(up) && len(sub(self.at(bone), self.at(up))) > far)
    }

    /// How well `[hip, knee, ankle]` looks like a leg (lower is better), and which side it is
    /// on (true: the right); none when it is no leg.
    fn leg_score(
        &self,
        [hip, knee, ankle]: [usize; 3],
        head: usize,
        spine: usize,
        axes: &Axes,
    ) -> Option<(f32, bool)> {
        let (upper, lower) = (
            sub(self.at(knee), self.at(hip)),
            sub(self.at(ankle), self.at(knee)),
        );
        let side = dot(sub(self.at(hip), self.at(spine)), axes.right);
        let knee_between = above(self.parents, ankle)
            .take_while(|&up| up != knee)
            .any(|up| {
                self.known.animated(up)
                    && LEG_SEGMENT.contains(&len(sub(self.at(up), self.at(knee))))
            });
        let fits = HIP_SIDE.contains(&side.abs())
            && HIP_TO_HEAD.contains(&len(sub(self.at(head), self.at(hip))))
            && [upper, lower]
                .iter()
                .all(|v| LEG_SEGMENT.contains(&len(*v)))
            && !knee_between;
        let still = if self.known.animated(ankle) {
            0.0
        } else {
            STILL_ANKLE
        };
        fits.then(|| {
            (
                (len(upper) - len(lower)).abs() + (len(lower) - SHIN).abs() + still,
                side > 0.0,
            )
        })
    }

    /// Both legs' `[hip, knee, ankle]` (left, right): two chains hanging from the torso.
    pub fn legs(&self, head: usize, spine: usize, axes: &Axes) -> [Option<[usize; 3]>; 2] {
        let mut sides: [Option<(f32, [usize; 3])>; 2] = [None, None];
        for ankle in 0..self.bones.len() {
            let Some(knee) = self.joint_above(ankle, LEG_JOINT) else {
                continue;
            };
            let Some(hip) = self.joint_above(knee, LEG_JOINT) else {
                continue;
            };
            let chain = [hip, knee, ankle];
            let Some((score, right)) = self.leg_score(chain, head, spine, axes) else {
                continue;
            };
            let side = &mut sides[usize::from(right)];
            let usable =
                Leg::of(chain, self.bones, self.parents).is_some_and(|leg| leg.ankle.is_some());
            if usable && side.is_none_or(|(best, _)| score < best) {
                *side = Some((score, chain));
            }
        }
        sides.map(|side| side.map(|(_, chain)| chain))
    }

    /// The bones that may end an arm: animated ones, and those with two children or more (the
    /// fingers' roots).
    fn wrist_candidates(&self) -> Vec<bool> {
        let mut children = vec![0_usize; self.parents.len()];
        for &parent in self.parents.iter().flatten() {
            children[parent] += 1;
        }
        (0..self.parents.len())
            .map(|bone| self.known.animated(bone) || children[bone] >= 2)
            .collect()
    }

    /// How well `[shoulder, elbow, wrist]` looks like an arm (lower is better) and its side.
    fn arm_score(
        &self,
        [shoulder, elbow, wrist]: [usize; 3],
        head: usize,
        spine: usize,
        axes: &Axes,
    ) -> Option<(f32, bool)> {
        let ups = |bone: usize| above(self.parents, bone).collect::<Vec<_>>();
        if !ups(shoulder).contains(&spine) || ups(head).contains(&shoulder) {
            return None;
        }
        let upper = len(sub(self.at(elbow), self.at(shoulder)));
        let lower = len(sub(self.at(wrist), self.at(elbow)));
        let side = dot(sub(self.at(shoulder), self.at(head)), axes.right);
        let fits = UPPER_ARM.contains(&upper)
            && FOREARM.contains(&lower)
            && SHOULDER_TO_HEAD.contains(&len(sub(self.at(shoulder), self.at(head))))
            && side.abs() >= SHOULDER_SIDE;
        fits.then(|| {
            (
                (upper - UPPER_ARM_USUAL).abs() + (lower - FOREARM_USUAL).abs(),
                side > 0.0,
            )
        })
    }

    /// Both arms' `[shoulder, elbow, wrist]` (left, right), where found.
    pub fn arms(&self, head: usize, spine: usize, axes: &Axes) -> [Option<[usize; 3]>; 2] {
        let tips = self.wrist_candidates();
        let mut sides: [Option<(f32, [usize; 3])>; 2] = [None, None];
        for wrist in (0..self.bones.len()).filter(|&bone| tips[bone]) {
            let Some(elbow) = self.joint_above(wrist, ARM_JOINT) else {
                continue;
            };
            let Some(shoulder) = self.joint_above(elbow, ARM_JOINT) else {
                continue;
            };
            let chain = [shoulder, elbow, wrist];
            let Some((score, right)) = self.arm_score(chain, head, spine, axes) else {
                continue;
            };
            let side = &mut sides[usize::from(right)];
            if Arm::of(chain, self.bones, self.parents).is_some()
                && side.is_none_or(|(best, _)| score < best)
            {
                *side = Some((score, chain));
            }
        }
        sides.map(|side| side.map(|(_, chain)| chain))
    }

    /// Where a foot's toes are from its ankle: the widest of its children within reach, else of
    /// the bones further below it.
    pub fn toes(&self, ankle: usize) -> Option<V> {
        let offset = |bone: usize| sub(self.at(bone), self.at(ankle));
        let near = |bone: &usize| TOES.contains(&len(offset(*bone)));
        let widest = |a: &usize, b: &usize| len(offset(*a)).total_cmp(&len(offset(*b)));
        let below = |bone: usize| {
            above(self.parents, bone)
                .take(TOE_HOPS)
                .any(|up| up == ankle)
        };
        let after = || ankle + 1..self.bones.len();
        after()
            .filter(|&bone| self.parents[bone] == Some(ankle))
            .filter(near)
            .max_by(widest)
            .or_else(|| {
                after()
                    .filter(|&bone| below(bone))
                    .filter(near)
                    .max_by(widest)
            })
            .map(offset)
    }
}
