// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/pose.rs` (`Bones`, `STEPS_TO_KNOW`, `bones_of`, `learned`). Changed by the ROME
// VI contributors, 2026: the game's step is seen from its two entries (where it starts, and
// where the pose is composed after it) instead of around it, so what was set before is kept by
// skeleton until the compose; the bones' maps take the clock-free counters only; tests. Commit
// 7a200d82 (its pull request 1810) taken in 2026: a bone learned as driven is the animation's
// again once an animation sets it for `STEPS_TO_RETURN` steps in a row (`Bones::saw`).

//! What a rig's bones are, learned from the game's own steps.
//!
//! An animation sets some of a body's bones; the game then works out others from them (muscles,
//! joints, clothes: the "driven" bones) in a step of its own ([`super::hooks`]). A driven bone
//! must never be sent nor written: the game works it out from the others, and a body whose
//! driven bones were written tore apart. So before a pose of a rig is sent or shown, the game's
//! steps are watched: a bone not set before the step and set after it is driven; a bone set
//! before it is an animation's. After [`STEPS_TO_KNOW`] steps the rig is known. A body lying or
//! falling with no animation on its arms has them worked out by the game too, for as long as that
//! lasts: a bone an animation sets again for [`STEPS_TO_RETURN`] steps in a row is the
//! animation's again.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// Steps watched before a rig's bones count as known.
pub const STEPS_TO_KNOW: usize = 60;
/// Steps in a row an animation must set a bone learned as driven before it is the animation's
/// again.
pub const STEPS_TO_RETURN: u8 = 60;
/// The bones below this are the body's base: written on a stand-in unless driven, whether an
/// animation was seen setting them or not.
pub const BASE_BONES: usize = 4;
/// The most skeletons whose steps are watched at once; more forget the rest.
const MOST_WATCHED: usize = 64;

/// What is known of one rig's shared bones.
#[derive(Debug)]
pub struct Bones {
    driven: Vec<AtomicBool>,
    animated: Vec<AtomicBool>,
    /// For a bone learned as driven: the steps in a row an animation has set it since.
    back: Vec<AtomicU8>,
    seen: AtomicUsize,
}

impl Bones {
    pub fn new(shared: usize) -> Self {
        let none = || (0..shared).map(|_| AtomicBool::new(false)).collect();
        Bones {
            driven: none(),
            animated: none(),
            back: (0..shared).map(|_| AtomicU8::new(0)).collect(),
            seen: AtomicUsize::new(0),
        }
    }

    /// How many shared bones the rig has.
    pub fn len(&self) -> usize {
        self.driven.len()
    }

    pub fn is_empty(&self) -> bool {
        self.driven.is_empty()
    }

    /// The game works bone `bone` out itself.
    pub fn driven(&self, bone: usize) -> bool {
        self.driven
            .get(bone)
            .is_some_and(|driven| driven.load(Ordering::Relaxed))
    }

    /// An animation sets bone `bone`, and the game does not work it out.
    pub fn animated(&self, bone: usize) -> bool {
        !self.driven(bone)
            && self
                .animated
                .get(bone)
                .is_some_and(|animated| animated.load(Ordering::Relaxed))
    }

    /// Whether a stand-in's bone `bone` may be written: a base bone unless driven, any other only
    /// when an animation was seen setting it (a write before that would itself look like one).
    pub fn writable(&self, bone: usize) -> bool {
        if bone < BASE_BONES {
            !self.driven(bone)
        } else {
            self.animated(bone)
        }
    }

    /// Whether enough steps were seen to tell the driven bones.
    pub fn known(&self) -> bool {
        self.seen.load(Ordering::Relaxed) >= STEPS_TO_KNOW
    }

    /// The bones worth sending: an animation's once the rig is known, every one before.
    pub fn worth_sending(&self) -> Vec<bool> {
        let known = self.known();
        (0..self.len())
            .map(|bone| !known || self.animated(bone))
            .collect()
    }

    /// One step seen: for each bone, whether it was set before the step and after it.
    pub fn step(&self, before: &[bool], after: &[bool]) {
        for (bone, (&was, &now)) in before.iter().zip(after).enumerate().take(self.len()) {
            if now {
                self.saw(bone, was);
            }
        }
        self.seen.fetch_add(1, Ordering::Relaxed);
    }

    /// Bone `bone` set in a step: by an animation (set `before` the game's own work) or by that
    /// work. A bone learned as driven that an animation sets again, step after step, is the
    /// animation's again; one the game always works out stays driven, as nothing writes a bone
    /// known as driven.
    fn saw(&self, bone: usize, before: bool) {
        if !before {
            self.driven[bone].store(true, Ordering::Relaxed);
            self.back[bone].store(0, Ordering::Relaxed);
            return;
        }
        self.animated[bone].store(true, Ordering::Relaxed);
        if self.driven(bone) {
            let steps = self.back[bone].load(Ordering::Relaxed).saturating_add(1);
            self.back[bone].store(steps, Ordering::Relaxed);
            if steps >= STEPS_TO_RETURN {
                self.driven[bone].store(false, Ordering::Relaxed);
            }
        }
    }
}

/// Each rig's bones, by its print.
static RIGS: RwLock<Option<HashMap<u32, Arc<Bones>>>> = RwLock::new(None);
/// The skeletons whose steps are watched (the local player's), with their rig's bones.
static WATCHED: RwLock<Option<HashMap<u64, Arc<Bones>>>> = RwLock::new(None);
/// Whether any skeleton is watched: the hooks' quick test.
static WATCHING: AtomicBool = AtomicBool::new(false);
/// What each watched skeleton had set when its step started, until its pose is composed.
static BEFORE: Mutex<Option<HashMap<u64, Vec<bool>>>> = Mutex::new(None);

/// The bones of the rig of print `print`, with `shared` shared bones.
pub fn of(print: u32, shared: usize) -> Arc<Bones> {
    let known = RIGS
        .read()
        .ok()
        .and_then(|rigs| rigs.as_ref()?.get(&print).cloned())
        .filter(|bones| bones.len() == shared);
    if let Some(bones) = known {
        return bones;
    }
    let Ok(mut rigs) = RIGS.write() else {
        return Arc::new(Bones::new(shared));
    };
    let bones = rigs
        .get_or_insert_default()
        .entry(print)
        .or_insert_with(|| Arc::new(Bones::new(shared)));
    if bones.len() != shared {
        *bones = Arc::new(Bones::new(shared));
    }
    Arc::clone(bones)
}

/// Watch the steps of these skeletons (and no others), each with its rig's bones.
pub fn watch(skeletons: HashMap<u64, Arc<Bones>>) {
    let skeletons = if skeletons.len() > MOST_WATCHED {
        HashMap::new()
    } else {
        skeletons
    };
    if let Ok(mut before) = BEFORE.lock()
        && let Some(before) = before.as_mut()
    {
        before.retain(|skeleton, _| skeletons.contains_key(skeleton));
    }
    if let Ok(mut watched) = WATCHED.write() {
        WATCHING.store(!skeletons.is_empty(), Ordering::Release);
        *watched = Some(skeletons);
    }
}

/// The bones of a watched skeleton.
pub(super) fn watched(skeleton: u64) -> Option<Arc<Bones>> {
    WATCHED.read().ok()?.as_ref()?.get(&skeleton).cloned()
}

/// Whether any skeleton is watched (the hooks' quick test).
pub(super) fn watching() -> bool {
    WATCHING.load(Ordering::Acquire)
}

/// A watched skeleton's step starts, with these bones set.
pub(super) fn started(skeleton: u64, set: Vec<bool>) {
    if let Ok(mut before) = BEFORE.try_lock() {
        before.get_or_insert_default().insert(skeleton, set);
    }
}

/// What a skeleton had set when its step started, taken.
pub(super) fn take_started(skeleton: u64) -> Option<Vec<bool>> {
    BEFORE.try_lock().ok()?.as_mut()?.remove(&skeleton)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bone_set_by_the_step_is_driven_one_set_before_is_animated() {
        let bones = Bones::new(6);
        assert!(!bones.known());
        assert_eq!(bones.worth_sending(), vec![true; 6]);
        for _ in 0..STEPS_TO_KNOW {
            // Bones 0, 1 and 4 set before; 2 and 5 set by the step; 3 never.
            bones.step(
                &[true, true, false, false, true, false],
                &[true, true, true, false, true, true],
            );
        }
        assert!(bones.known());
        assert!(bones.animated(0) && bones.animated(4));
        assert!(bones.driven(2) && bones.driven(5));
        assert!(!bones.animated(3) && !bones.driven(3));
        assert_eq!(
            bones.worth_sending(),
            vec![true, true, false, false, true, false]
        );
        // A base bone is written unless driven; another only when an animation's.
        assert!(bones.writable(3));
        assert!(!bones.writable(2));
        assert!(bones.writable(4) && !bones.writable(5));
    }

    #[test]
    fn a_bone_the_game_worked_out_for_a_while_goes_back_to_the_animation() {
        /// Set before the game's step (by an animation), and set by it.
        const ANIMATION: [bool; 2] = [true, false];
        /// Set by the game's step alone.
        const GAME: [bool; 2] = [false, false];
        const AFTER: [bool; 2] = [true, true];
        let bones = Bones::new(2);
        for _ in 0..STEPS_TO_KNOW {
            bones.step(&ANIMATION, &AFTER);
        }
        assert!(bones.animated(0) && bones.writable(0) && bones.driven(1));
        // Down on the ground with no animation on the arm: the game works it out.
        bones.step(&GAME, &AFTER);
        assert!(bones.driven(0) && !bones.writable(0));
        // Now and then is not enough: it has to be step after step.
        for _ in 0..3 {
            for _ in 1..STEPS_TO_RETURN {
                bones.step(&ANIMATION, &AFTER);
            }
            assert!(bones.driven(0));
            bones.step(&GAME, &AFTER);
        }
        for _ in 0..STEPS_TO_RETURN {
            bones.step(&ANIMATION, &AFTER);
        }
        assert!(!bones.driven(0) && bones.animated(0) && bones.writable(0));
        // The bone the game always works out stays driven.
        assert!(bones.driven(1) && !bones.writable(1));
    }

    #[test]
    fn a_rig_s_bones_are_shared_by_print() {
        let one = of(0xA11CE, 3);
        let again = of(0xA11CE, 3);
        assert!(Arc::ptr_eq(&one, &again));
        // Another count under the same print: a rig of its own.
        assert_eq!(of(0xA11CE, 5).len(), 5);
    }
}
