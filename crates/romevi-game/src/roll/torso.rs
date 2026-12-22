// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 7f158665:
// `mods/sixm/src/tumble.rs` (`made`'s torso and chin, `level`, `level_axes`, `core_of`,
// `held_above`). Changed by the ROME VI contributors, 2026: the world's places come in as
// values (the framework asks the game for them); the bounds are named constants; split into
// steps.

//! A body's torso: the spine bone the back bends at, the chin, the bone the whole body turns
//! with, and the body's level directions from where the game has it in the world.

use super::limbs::{Body, Joint, Pivot, above, place};
use super::vector::{Axes, STILL, V, cross, direction, dot, len, sub};

/// A spine bone is this far from the head (metres)...
const SPINE_TO_HEAD: std::ops::Range<f32> = 0.38..0.82;
/// ...and the nearest to this wins.
const SPINE_USUAL: f32 = 0.58;
/// The chin's bone is within this of the head.
const CHIN_REACH: f32 = 0.16;
/// A bone that tells the body's sides apart is this far from the line up its back.
const GUIDE_REACH: std::ops::Range<f32> = 0.1..1.2;
/// A direction this close to a level one (its part along it) is taken as level.
const NEARLY_LEVEL: f32 = 0.9;
/// The longest chain walked when looking for the bone shared by the torso and the hips.
const CORE_HOPS: usize = 64;

/// The bones of a body's torso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Torso {
    pub head: usize,
    /// Where the back bends.
    pub spine: usize,
    /// A bone off to one side of the back, whose place in the world gives the body's sides.
    pub guide: usize,
}

/// Where the game has the body in the world, for its level directions and its floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// The torso's head, spine and guide in the world.
    pub head: V,
    pub spine: V,
    pub guide: V,
    /// The body's heading, radians (0 faces north, the game's way round).
    pub heading: f32,
    /// How high the head is over the floor, metres: none where the floor is not known.
    pub head_over_floor: Option<f32>,
}

impl Body<'_> {
    /// The torso below `head` (a bone the game names by its tag).
    pub fn torso(&self, head: usize) -> Result<Torso, &'static str> {
        let at = |bone: usize| place(&self.bones[bone]);
        let from_head = |bone: usize| len(sub(at(head), at(bone)));
        let spine = above(self.parents, head)
            .filter(|&bone| self.known.animated(bone) && self.parents[bone].is_some())
            .filter(|&bone| SPINE_TO_HEAD.contains(&from_head(bone)))
            .min_by(|&a, &b| {
                let off = |bone| (from_head(bone) - SPINE_USUAL).abs();
                off(a).total_cmp(&off(b))
            })
            .ok_or("torso")?;
        let up = direction(sub(at(head), at(spine))).ok_or("torso")?;
        let reach = |bone: usize| len(cross(up, sub(at(bone), at(spine))));
        let guide = (0..self.bones.len())
            .filter(|&bone| self.known.animated(bone) && GUIDE_REACH.contains(&reach(bone)))
            .max_by(|&a, &b| reach(a).total_cmp(&reach(b)))
            .ok_or("body direction")?;
        Ok(Torso { head, spine, guide })
    }

    /// The chin's bone: the head or a bone just above it that the game animates.
    pub fn chin(&self, torso: &Torso) -> Option<Pivot> {
        let at = |bone: usize| place(&self.bones[bone]);
        std::iter::once(torso.head)
            .chain(above(self.parents, torso.head))
            .take_while(|&bone| {
                bone != torso.spine && len(sub(at(bone), at(torso.head))) < CHIN_REACH
            })
            .filter(|&bone| self.known.animated(bone))
            .find_map(|bone| Pivot::new(bone, self.bones, self.parents))
    }

    /// The body's level directions in its space: up as the world's, ahead as the body faces.
    pub fn level(&self, torso: &Torso, placed: &Placed) -> Option<Axes> {
        let at = |bone: usize| place(&self.bones[bone]);
        let here = Axes::from_side(at(torso.head), at(torso.spine), at(torso.guide))?;
        let there = Axes::from_side(placed.head, placed.spine, placed.guide)?;
        let local = |v: V| here.map([dot(v, there.right), dot(v, there.forward), dot(v, there.up)]);
        let (sin, cos) = placed.heading.sin_cos();
        level(local([0.0, 0.0, 1.0]), local([cos, sin, 0.0]))
    }

    /// The bone the whole body turns with: the highest bone above the spine and both hips that
    /// has a parent of its own, or their root.
    pub fn core(&self, ends: [usize; 3]) -> Option<usize> {
        let chain = |bone: usize| {
            std::iter::successors(Some(bone), |&up| self.parents[up])
                .take(CORE_HOPS)
                .collect::<Vec<_>>()
        };
        let chains = ends.map(chain);
        let shared: Vec<usize> = chains[0]
            .iter()
            .copied()
            .filter(|bone| chains[1].contains(bone) && chains[2].contains(bone))
            .collect();
        shared
            .iter()
            .rev()
            .copied()
            .find(|&bone| self.parents[bone].is_some())
            .or_else(|| shared.last().copied())
    }

    /// The animated bones between `ends` and `core` that the roll does not turn itself: held as
    /// they were at the start, so the game's own motion does not show through.
    pub fn held(&self, ends: &[usize], driven: &[usize], core: usize) -> Vec<Joint> {
        let mut held: Vec<usize> = ends
            .iter()
            .flat_map(|&end| above(self.parents, end).take_while(move |&up| up != core))
            .filter(|bone| self.known.animated(*bone) && !driven.contains(bone))
            .collect();
        held.sort_unstable();
        held.dedup();
        held.into_iter()
            .filter_map(|bone| Some(Pivot::new(bone, self.bones, self.parents)?.turned(STILL)))
            .collect()
    }
}

/// The level directions from up and right as the body's space has them.
fn level(up: V, right: V) -> Option<Axes> {
    let up = direction(up)?;
    let forward = direction(cross(up, right))?;
    if up[2] > NEARLY_LEVEL && forward[1] > NEARLY_LEVEL {
        return Some(Axes::LEVEL);
    }
    Some(Axes {
        right: cross(forward, up),
        forward,
        up,
    })
}
