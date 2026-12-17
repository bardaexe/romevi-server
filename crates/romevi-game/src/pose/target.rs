// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/pose.rs` (`Pose`, `HOLD_POSES`, `held_over`, `Target`, `displayed`,
// `player_offset`, `write`, `target_of`). Changed by the ROME VI contributors, 2026: the pose
// to show is worked out once a frame by the framework (from one pose to the next, at the
// player's delay) and handed over whole, so the hooks only write; a held bone counts poses
// only; no shared peds' poses; named constants; tests.

//! What a stand-in's skeleton is to show, and writing it into the pose data the game builds the
//! body from.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};

use super::bones::Bones;
use super::math::{blend_place, blend_rotation};
use super::skeleton::{shape_raw, slots};

/// How many poses a bone a pose left out keeps the turn it last came with.
pub const HOLD_POSES: u8 = 12;
/// The body's base bones' places: written only when within this many metres of the base.
const BASE_REACH: f32 = 1.6;
/// The bones below this are the base, whose place may be anywhere within [`BASE_REACH`].
const BASE_PLACES: usize = 2;
/// Any other bone's place may move this share of its length from where the stand-in's own rig
/// has it (the rig gives the body's proportions)...
const PLACE_SHARE: f32 = 0.15;
/// ...or this many metres, whichever is more.
const PLACE_SLACK: f32 = 0.005;

/// A pose as shown: a turn for each shared bone that has one, and the places sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub turns: Vec<Option<[f32; 4]>>,
    pub places: Vec<(usize, [f32; 3])>,
    /// How many poses ago each bone's turn came (0: in this one).
    ages: Vec<u8>,
}

impl Shown {
    /// A pose of `shared` bones with these turns and places (bones past `shared` left out).
    pub fn new(
        shared: usize,
        turns: impl IntoIterator<Item = (usize, [f32; 4])>,
        places: impl IntoIterator<Item = (usize, [f32; 3])>,
    ) -> Self {
        let mut shown = Shown {
            turns: vec![None; shared],
            places: Vec::new(),
            ages: vec![0; shared],
        };
        for (bone, turn) in turns {
            if let Some(slot) = shown.turns.get_mut(bone) {
                *slot = Some(turn);
            }
        }
        shown.places = places
            .into_iter()
            .filter(|(bone, _)| *bone < shared)
            .collect();
        shown
    }

    /// This pose with the turns it left out taken from `before`, where those came at most
    /// [`HOLD_POSES`] poses ago: a sender that cannot fit every bone in one pose sends some in
    /// turns.
    pub fn held_over(mut self, before: &Shown) -> Shown {
        if before.turns.len() != self.turns.len() {
            return self;
        }
        for bone in 0..self.turns.len() {
            if self.turns[bone].is_some() {
                continue;
            }
            let age = before.ages.get(bone).copied().unwrap_or(u8::MAX);
            if let Some(turn) = before.turns[bone]
                && age < HOLD_POSES
            {
                self.turns[bone] = Some(turn);
                self.ages[bone] = age + 1;
            }
        }
        self
    }

    /// From `from` to `self`, `t` of the way: a bone only one of them turns keeps that turn.
    pub fn from(&self, from: &Shown, t: f32) -> Shown {
        if from.turns.len() != self.turns.len() {
            return self.clone();
        }
        let turns = self
            .turns
            .iter()
            .zip(&from.turns)
            .map(|(to, from)| match (from, to) {
                (Some(a), Some(b)) => Some(blend_rotation(*a, *b, t)),
                (_, to) => *to,
            })
            .collect();
        let places = self
            .places
            .iter()
            .map(|&(bone, to)| {
                let from = from.places.iter().find(|(other, _)| *other == bone);
                (bone, from.map_or(to, |(_, a)| blend_place(*a, to, t)))
            })
            .collect();
        Shown {
            turns,
            places,
            ages: self.ages.clone(),
        }
    }
}

/// What one stand-in's skeleton shows this frame.
#[derive(Clone, Debug)]
pub struct Target {
    /// The rig's shared bone count: a skeleton of another is left alone.
    pub shared: usize,
    pub bones: Arc<Bones>,
    pub shown: Shown,
    /// How much of the pose goes over the stand-in's own (0 to 1).
    pub weight: f32,
}

/// The stand-ins' targets, by skeleton.
static TARGETS: RwLock<Option<HashMap<u64, Arc<Target>>>> = RwLock::new(None);
/// Whether any skeleton has a target: the hooks' quick test.
static ANY: AtomicBool = AtomicBool::new(false);
/// How many times a target was written.
pub(super) static WRITTEN: AtomicUsize = AtomicUsize::new(0);

/// The targets to show from now on, by skeleton: every other skeleton shows its own animation.
pub fn set(targets: HashMap<u64, Target>) {
    let targets: HashMap<u64, Arc<Target>> = targets
        .into_iter()
        .map(|(skeleton, target)| (skeleton, Arc::new(target)))
        .collect();
    if let Ok(mut all) = TARGETS.write() {
        ANY.store(!targets.is_empty(), Ordering::Release);
        *all = Some(targets);
    }
}

/// Skeleton `skeleton`'s target, if it has one.
pub(super) fn of(skeleton: u64) -> Option<Arc<Target>> {
    TARGETS.read().ok()?.as_ref()?.get(&skeleton).cloned()
}

/// Whether any skeleton has a target (the hooks' quick test).
pub(super) fn any() -> bool {
    ANY.load(Ordering::Acquire)
}

/// Whether a place sent for bone `bone` may go where the stand-in's rig has `game`: the base
/// within [`BASE_REACH`], any other bone near its own length.
pub fn place_fits(bone: usize, game: [f32; 4], sent: [f32; 3]) -> bool {
    if bone < BASE_PLACES {
        return sent.iter().map(|v| v * v).sum::<f32>() <= BASE_REACH * BASE_REACH;
    }
    let length = game[..3].iter().map(|v| v * v).sum::<f32>();
    let moved = (0..3).map(|k| (sent[k] - game[k]).powi(2)).sum::<f32>();
    length.is_finite()
        && moved <= (PLACE_SHARE * PLACE_SHARE * length).max(PLACE_SLACK * PLACE_SLACK)
}

/// `target` written into the pose data `skeleton` is being built from.
///
/// # Safety
/// `frame` and `map` are the pose data the game builds `skeleton` from on this thread now.
pub(super) unsafe fn write(skeleton: u64, frame: u64, map: u64, target: &Target) {
    // SAFETY: the caller's promise.
    let Some(shape) = (unsafe { shape_raw(skeleton) }) else {
        return;
    };
    // A driven bone written before it is known as one would never be known.
    if shape.shared != target.shared || !target.bones.known() || target.weight <= 0.0 {
        return;
    }
    let weight = target.weight.min(1.0);
    for (bone, turn) in target.shown.turns.iter().enumerate() {
        let Some(turn) = turn else { continue };
        if !target.bones.writable(bone) {
            continue;
        }
        // SAFETY: the caller's pose data, `bone` below the shared count.
        let Some(slot) = (unsafe { slots(frame, map, bone) }).0 else {
            continue;
        };
        // SAFETY: a slot of the pose data being built on this thread.
        unsafe {
            let value = if weight < 1.0 {
                let game = slot.read_unaligned();
                if super::math::unit(game).is_none() {
                    continue;
                }
                blend_rotation(game, *turn, weight)
            } else {
                *turn
            };
            slot.write_unaligned(value);
        }
    }
    for &(bone, sent) in &target.shown.places {
        if !target.bones.writable(bone) {
            continue;
        }
        // SAFETY: as above.
        let Some(slot) = (unsafe { slots(frame, map, bone) }).1 else {
            continue;
        };
        // SAFETY: as above.
        unsafe {
            let game = slot.read_unaligned();
            if !place_fits(bone, game, sent) || !game[..3].iter().all(|v| v.is_finite()) {
                continue;
            }
            let value = blend_place([game[0], game[1], game[2]], sent, weight);
            slot.write_unaligned([value[0], value[1], value[2], 0.0]);
        }
    }
    WRITTEN.fetch_add(1, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    const STILL: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    const TURNED: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

    #[test]
    fn a_bone_left_out_keeps_its_last_turn_a_while() {
        let first = Shown::new(3, [(0, STILL), (1, TURNED), (2, STILL)], []);
        let mut shown = first.clone();
        for _ in 0..HOLD_POSES {
            shown = Shown::new(3, [(0, STILL), (2, STILL)], []).held_over(&shown);
            assert_eq!(shown.turns[1], Some(TURNED));
        }
        shown = Shown::new(3, [(0, STILL)], []).held_over(&shown);
        assert_eq!(shown.turns[1], None);
        assert_eq!(shown.turns[2], Some(STILL));
        // Another rig's pose holds nothing over.
        assert_eq!(
            Shown::new(2, [], []).held_over(&first).turns,
            vec![None, None]
        );
    }

    #[test]
    fn a_pose_is_shown_between_two() {
        let from = Shown::new(2, [(0, STILL)], [(0, [0.0, 0.0, 0.0])]);
        let to = Shown::new(2, [(0, STILL), (1, TURNED)], [(0, [0.0, 0.0, 1.0])]);
        let half = to.from(&from, 0.5);
        assert_eq!(half.turns[1], Some(TURNED));
        assert_eq!(half.places, vec![(0, [0.0, 0.0, 0.5])]);
        // Bones past the rig are dropped.
        assert_eq!(Shown::new(1, [(5, STILL)], [(5, [0.0; 3])]).places, vec![]);
    }

    #[test]
    fn places_stay_near_the_stand_in_s_own_rig() {
        assert!(place_fits(0, [0.0; 4], [0.0, 0.0, 1.5]));
        assert!(!place_fits(1, [0.0; 4], [0.0, 0.0, 2.0]));
        // A 40 cm bone may move 6 cm, not 10.
        assert!(place_fits(5, [0.4, 0.0, 0.0, 0.0], [0.4, 0.05, 0.0]));
        assert!(!place_fits(5, [0.4, 0.0, 0.0, 0.0], [0.4, 0.1, 0.0]));
        // A bone of no length: the slack only.
        assert!(place_fits(5, [0.0; 4], [0.004, 0.0, 0.0]));
        assert!(!place_fits(5, [f32::NAN, 0.0, 0.0, 0.0], [0.0; 3]));
    }
}
