// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/pose.rs` (`COMPOSE`, `ENTRY`, `DRIVERS`, `DRIVERS_ENTRY`, `drivers`, `hooked`,
// `learned`). Changed by the ROME VI contributors, 2026: both functions get an entry hook from
// the runtime at attach (the runtime checks their first bytes) instead of a detour of their
// own; with no way to run after the drivers' step, what it set is compared at the compose's
// entry, which follows it; every pointer is checked before it is read; a panic is caught.

//! The two places in the game's frame where a body's pose is built, hooked at their entries.
//!
//! - **The driven bones' step** ([`DRIVERS`], `(job)`): the game works out the bones it drives
//!   from those an animation set. The job holds the pose data (`+0x28`), the creature
//!   (`+0x40`, whose `+0x40` is the skeleton) and the map's holder (`+0x48`, whose first word's
//!   `+0x20` is the map). A stand-in's target is written here, before the step, so the game
//!   drives its bones from the player's; and what is set is noted, to learn which bones are
//!   driven ([`super::bones`]).
//! - **The compose** ([`COMPOSE`], `(skeleton, frame, map, ...)`), after the step and after the
//!   limbs are put on the ground: what the step set is compared with what was noted, and a
//!   target is written again (a body far off has the step skipped).
//!
//! Both pass every call through untouched until [`super::enable`]d and while no skeleton is
//! watched or has a target.

use std::sync::atomic::{AtomicUsize, Ordering};

use romevi_abi::Regs;

use super::bones::{self, Bones};
use super::skeleton::{is_set, shape_raw, slots};
use super::target;
use crate::image::{HEAP, Image};

/// The driven bones' step: `(job)`.
pub const DRIVERS: u64 = 0x48B_3530;
/// Its first bytes in this build: six pushes and `sub rsp, 0C8h`.
pub const DRIVERS_ENTRY: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xC8,
    0x00, 0x00, 0x00,
];
/// The compose: `(skeleton, frame, map, ...)`.
pub const COMPOSE: u64 = 0x4DA_5740;
/// Its first bytes in this build: six pushes and `sub rsp, 128h`.
pub const COMPOSE_ENTRY: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x28,
    0x01, 0x00, 0x00,
];
/// Where a drivers' job keeps the pose data, the creature and the map's holder.
const JOB_FRAME: u64 = 0x28;
const JOB_CREATURE: u64 = 0x40;
const JOB_MAP: u64 = 0x48;
/// Where a creature keeps its skeleton.
const CREATURE_SKELETON: u64 = 0x40;
/// Where the map starts in what the map's holder points at.
const MAP_START: u64 = 0x20;

/// How many of the steps had a stand-in's target written, and how many composes.
pub(super) static DRIVEN: AtomicUsize = AtomicUsize::new(0);
pub(super) static COMPOSED: AtomicUsize = AtomicUsize::new(0);

/// The hooks the runtime refused, by name.
pub(super) fn install(image: &Image) -> Vec<&'static str> {
    let host = image.host();
    let mut refused = Vec::new();
    let entries: [(&'static str, u64, &[u8], romevi_abi::Before); 2] = [
        ("body pose drivers", DRIVERS, &DRIVERS_ENTRY, drivers),
        ("body pose compose", COMPOSE, &COMPOSE_ENTRY, compose),
    ];
    for (name, offset, entry, before) in entries {
        // SAFETY: the runtime checks the entry's bytes before patching; the hooks read only the
        // game's own pose data and write only the slots of skeletons the framework named.
        let code = unsafe { (host.hook)(image.at(offset), entry.as_ptr(), entry.len(), before) };
        if code != 0 {
            refused.push(name);
        }
    }
    refused
}

/// Whether the hooks have anything to do now.
fn busy() -> bool {
    super::enabled() && (target::any() || bones::watching())
}

/// A word of the game's at `address`, when the address may be one.
///
/// # Safety
/// `address`, when in the heap, is memory the game keeps live through the hook.
unsafe fn word(address: u64) -> Option<u64> {
    // SAFETY: the caller's promise.
    HEAP.contains(&address)
        .then(|| unsafe { *(address as *const u64) })
}

/// The drivers' job's skeleton, pose data and map.
///
/// # Safety
/// `job` is the job the game is about to run.
unsafe fn parts(job: u64) -> Option<(u64, u64, u64)> {
    // SAFETY: the caller's promise; each pointer is checked before it is read.
    unsafe {
        let frame = word(job + JOB_FRAME)?;
        let creature = word(job + JOB_CREATURE)?;
        let holder = word(job + JOB_MAP)?;
        let map = word(holder)?;
        let skeleton = word(creature + CREATURE_SKELETON)?;
        (HEAP.contains(&frame) && HEAP.contains(&map) && HEAP.contains(&skeleton)).then_some((
            skeleton,
            frame,
            map + MAP_START,
        ))
    }
}

/// Which of a skeleton's shared bones have their turn set in the pose data.
///
/// # Safety
/// As [`target::write`].
unsafe fn set_now(skeleton: u64, frame: u64, map: u64, bones: &Bones) -> Option<Vec<bool>> {
    // SAFETY: the caller's promise.
    let shape = unsafe { shape_raw(skeleton) }?;
    if shape.shared != bones.len() {
        return None;
    }
    let read = |bone: usize| {
        // SAFETY: the caller's pose data, `bone` below the shared count.
        unsafe { slots(frame, map, bone) }
            .0
            .map(|slot| unsafe { slot.cast::<[u32; 4]>().read_unaligned() })
    };
    Some(
        (0..shape.shared)
            .map(|bone| read(bone).is_some_and(is_set))
            .collect(),
    )
}

/// The bones whose steps are learned on `skeleton`: a stand-in's target's, or a watched one's.
fn learning(skeleton: u64, target: Option<&target::Target>) -> Option<std::sync::Arc<Bones>> {
    target
        .map(|target| std::sync::Arc::clone(&target.bones))
        .or_else(|| bones::watched(skeleton))
}

unsafe extern "C" fn drivers(regs: *mut Regs) {
    if !busy() {
        return;
    }
    // SAFETY: the thunk's saved registers, valid for this call.
    let job = unsafe { (*regs).rcx };
    let _ = std::panic::catch_unwind(|| {
        // SAFETY: the job the game is about to run.
        let Some((skeleton, frame, map)) = (unsafe { parts(job) }) else {
            return;
        };
        let target = target::of(skeleton);
        if let Some(target) = &target {
            // SAFETY: the job's own pose data, built on this thread now.
            unsafe { target::write(skeleton, frame, map, target) };
            DRIVEN.fetch_add(1, Ordering::Relaxed);
        }
        if let Some(bones) = learning(skeleton, target.as_deref())
            // SAFETY: as above.
            && let Some(set) = unsafe { set_now(skeleton, frame, map, &bones) }
        {
            bones::started(skeleton, set);
        }
    });
}

unsafe extern "C" fn compose(regs: *mut Regs) {
    if !busy() {
        return;
    }
    // SAFETY: the thunk's saved registers, valid for this call.
    let (skeleton, frame, map) = unsafe { ((*regs).rcx, (*regs).rdx, (*regs).r8) };
    let _ = std::panic::catch_unwind(|| {
        if ![skeleton, frame, map]
            .iter()
            .all(|pointer| HEAP.contains(pointer))
        {
            return;
        }
        let target = target::of(skeleton);
        if let Some(before) = bones::take_started(skeleton)
            && let Some(bones) = learning(skeleton, target.as_deref())
            // SAFETY: the pose data the game composes `skeleton` from on this thread now.
            && let Some(after) = unsafe { set_now(skeleton, frame, map, &bones) }
        {
            bones.step(&before, &after);
        }
        if let Some(target) = &target {
            // SAFETY: as above.
            unsafe { target::write(skeleton, frame, map, target) };
            COMPOSED.fetch_add(1, Ordering::Relaxed);
        }
    });
}
