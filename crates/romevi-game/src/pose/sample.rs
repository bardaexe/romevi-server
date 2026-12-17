// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/pose.rs` (`Sample`, `sample`, `SHIFTED`, `Motion`, `select`, `encode`'s
// choice of bones). Changed by the ROME VI contributors, 2026: the skeleton is read with guarded
// reads; the choice gives the bones and their values, which the framework writes in the
// protocol's own pose format; named constants; tests.

//! The local player's body, read to be sent: each shared bone's turn and place against its
//! parent, and which of them to send.

use super::bones::Bones;
use super::math::{local, unit, valid_joint};
use super::skeleton::{self, Shape};
use crate::image::Image;

/// A bone that moved this far (metres) between two samples has its place sent.
pub const SHIFTED: f32 = 0.005;
/// How much of a bone's recent motion is kept at each sample: older motion fades.
const MOTION_KEPT: f32 = 0.9;
/// The longest chain of parents walked from a bone.
const MOST_HOPS: usize = 64;
/// The base bones whose turns every pose carries.
pub const ROOT_TURNS: usize = 4;
/// The base bones whose places every pose carries.
pub const ROOT_PLACES: usize = 2;
/// The most places one pose carries.
pub const MOST_PLACES: usize = 6;

/// One reading of a rig.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub shape: Shape,
    pub print: u32,
    /// Each shared bone's turn and place against its parent.
    pub locals: Vec<([f32; 4], [f32; 3])>,
    /// How far each bone's turn moves what hangs from it: the farthest bone below it, metres.
    pub reach: Vec<f32>,
}

/// Read `skeleton` (the local player's, found this frame) with guarded reads.
pub fn read(image: &Image, skeleton: u64) -> Option<Sample> {
    let shape = skeleton::shape(image, skeleton)?;
    if shape.shared == 0 {
        return None;
    }
    let parents = skeleton::parents(image, skeleton, &shape)?;
    let bones = skeleton::bones(image, &shape)?;
    let joint = |bone: &skeleton::Bone| (bone.turn, bone.at());
    let locals: Vec<([f32; 4], [f32; 3])> = (0..shape.shared)
        .map(|bone| match parents[bone] {
            Some(parent) => local(joint(&bones[parent]), joint(&bones[bone])),
            None => joint(&bones[bone]),
        })
        .collect();
    // These turns are in every pose: an unset one would go out as a rotation.
    if !locals
        .iter()
        .take(ROOT_TURNS)
        .all(|(turn, place)| valid_joint(*turn, *place))
    {
        return None;
    }
    Some(Sample {
        shape,
        print: skeleton::print(&parents),
        locals,
        reach: reach(&bones, &parents),
    })
}

/// Each bone's reach: the farthest of the bones below it.
fn reach(bones: &[skeleton::Bone], parents: &[Option<usize>]) -> Vec<f32> {
    let mut reach = vec![0f32; parents.len()];
    for bone in 0..parents.len() {
        let mut above = parents[bone];
        let mut hops = 0;
        while let Some(parent) = above.filter(|_| hops < MOST_HOPS) {
            let far = (0..3)
                .map(|k| (bones[bone].place[k] - bones[parent].place[k]).powi(2))
                .sum::<f32>()
                .sqrt();
            if far.is_finite() {
                reach[parent] = reach[parent].max(far);
            }
            above = parents[parent];
            hops += 1;
        }
    }
    reach
}

/// What a rig's bones did lately, to choose those sent. A bone that moved stays sent, still or
/// not: an arm held up to aim stops moving, and without it the stand-in's own arm would show.
#[derive(Clone, Debug, Default)]
pub struct Motion {
    pub previous: Vec<([f32; 4], [f32; 3])>,
    turned: Vec<f32>,
    moved: Vec<f32>,
    shifted: Vec<bool>,
    reach: Vec<f32>,
}

impl Motion {
    /// A new sample of the rig.
    pub fn observe(&mut self, sample: &Sample) {
        let locals = &sample.locals;
        if self.previous.len() != locals.len() {
            let count = locals.len();
            self.turned = vec![0.0; count];
            self.moved = vec![0.0; count];
            self.shifted = vec![false; count];
            self.reach.clear();
        } else {
            for (bone, ((a, p), (b, q))) in self.previous.iter().zip(locals).enumerate() {
                let dot = (0..4).map(|k| a[k] * b[k]).sum::<f32>();
                let norm = (a.iter().map(|v| v * v).sum::<f32>()
                    * b.iter().map(|v| v * v).sum::<f32>())
                .sqrt();
                let angle = if norm > 0.0 {
                    2.0 * (dot.abs() / norm).min(1.0).acos()
                } else {
                    0.0
                };
                let far = (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>().sqrt();
                self.turned[bone] = (self.turned[bone] * MOTION_KEPT).max(angle);
                self.moved[bone] = (self.moved[bone] * MOTION_KEPT).max(far);
                self.shifted[bone] |= far > SHIFTED;
            }
        }
        // The rig's reach, kept at its largest: a curled limb is as long.
        self.reach.resize(locals.len(), 0.0);
        for (kept, &now) in self.reach.iter_mut().zip(&sample.reach) {
            *kept = kept.max(now);
        }
        self.previous = locals.clone();
    }

    /// The bones to send, with what they hold: the base's turns and places always, then the
    /// bones `bones` says are worth it, at most `most_turns` turns and [`MOST_PLACES`] places,
    /// those that move more of the body first.
    pub fn choose(&self, bones: &Bones, most_turns: usize) -> Chosen {
        let worth = bones.worth_sending();
        let count = self.previous.len();
        let fine = |bone: usize| {
            worth.get(bone).copied().unwrap_or(true)
                && valid_joint(self.previous[bone].0, self.previous[bone].1)
        };
        let shifted: Vec<bool> = (0..count)
            .map(|bone| self.shifted[bone] && fine(bone))
            .collect();
        let in_play: Vec<bool> = (0..count).map(fine).collect();
        let placed = select(&shifted, &self.reach, &self.moved, ROOT_PLACES, MOST_PLACES);
        let turned = select(&in_play, &self.reach, &self.turned, ROOT_TURNS, most_turns);
        Chosen {
            turns: turned
                .into_iter()
                .map(|bone| {
                    let turn = self.previous[bone].0;
                    (bone, unit(turn).unwrap_or(turn))
                })
                .collect(),
            places: placed
                .into_iter()
                .map(|bone| (bone, self.previous[bone].1))
                .collect(),
        }
    }
}

/// The bones chosen to send, in the bones' order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub turns: Vec<(usize, [f32; 4])>,
    pub places: Vec<(usize, [f32; 3])>,
}

/// The first `roots` bones always, then those in play, at most `cap` in all: the farthest
/// reaching first and the most moving among equals; in the bones' order.
pub fn select(
    in_play: &[bool],
    reach: &[f32],
    recent: &[f32],
    roots: usize,
    cap: usize,
) -> Vec<usize> {
    let roots = roots.min(in_play.len());
    let mut chosen: Vec<usize> = (roots..in_play.len())
        .filter(|&bone| in_play[bone])
        .collect();
    if chosen.len() > cap.saturating_sub(roots) {
        let at = |list: &[f32], bone: usize| list.get(bone).copied().unwrap_or(0.0);
        chosen.sort_unstable_by(|&a, &b| {
            at(reach, b)
                .total_cmp(&at(reach, a))
                .then(at(recent, b).total_cmp(&at(recent, a)))
                .then(a.cmp(&b))
        });
        chosen.truncate(cap.saturating_sub(roots));
    }
    chosen.extend(0..roots);
    chosen.sort_unstable();
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    const STILL: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    fn sample(places: &[[f32; 3]]) -> Sample {
        Sample {
            shape: Shape::new(0x1000, places.len() as u32, places.len() as u32).unwrap(),
            print: 1,
            locals: places.iter().map(|place| (STILL, *place)).collect(),
            reach: (0..places.len())
                .map(|bone| 1.0 / (bone as f32 + 1.0))
                .collect(),
        }
    }

    #[test]
    fn the_base_always_goes_and_the_farthest_reaching_first() {
        let in_play = [false, false, true, true, true, true];
        let reach = [9.0, 9.0, 0.1, 0.5, 0.3, 0.5];
        let recent = [0.0, 0.0, 0.0, 0.1, 0.0, 0.2];
        assert_eq!(select(&in_play, &reach, &recent, 2, 4), vec![0, 1, 3, 5]);
        // Everything fits: everything in play, in order.
        assert_eq!(
            select(&in_play, &reach, &recent, 2, 10),
            vec![0, 1, 2, 3, 4, 5]
        );
        assert_eq!(select(&[true], &[0.0], &[0.0], 4, 10), vec![0]);
    }

    #[test]
    fn a_bone_that_moved_has_its_place_sent_from_then_on() {
        let bones = Bones::new(4);
        let mut motion = Motion::default();
        motion.observe(&sample(&[[0.0; 3]; 4]));
        let first = motion.choose(&bones, 10);
        assert_eq!(first.turns.len(), 4);
        assert_eq!(
            first.places.iter().map(|p| p.0).collect::<Vec<_>>(),
            vec![0, 1]
        );
        // Bone 3 moves 2 cm: its place goes, and keeps going once it is still.
        motion.observe(&sample(&[[0.0; 3], [0.0; 3], [0.0; 3], [0.02, 0.0, 0.0]]));
        motion.observe(&sample(&[[0.0; 3], [0.0; 3], [0.0; 3], [0.02, 0.0, 0.0]]));
        let later = motion.choose(&bones, 10);
        assert_eq!(
            later.places.iter().map(|p| p.0).collect::<Vec<_>>(),
            vec![0, 1, 3]
        );
        assert_eq!(later.places[2].1, [0.02, 0.0, 0.0]);
    }
}
