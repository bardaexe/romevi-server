// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/pose.rs` (the pose sharing's parts and its off switch) and `mods/sixm/src/pool.rs`
// (`with_skeleton`: a ped's skeleton through its getter, under the native lock). Changed by the
// ROME VI contributors, 2026: split into the modules below; the hooks are placed at attach and
// pass through until enabled; the ped is the one a script value names; the wire format and
// the sending are the framework's (`romevi-client`, `romevi-session`).

//! Other players' bodies as their own games drew them: the local player's skeleton read, and a
//! stand-in's skeleton given its player's pose while the game builds it.
//!
//! - [`skeleton`]: a ped's skeleton in memory, for this build.
//! - [`sample`]: the local player's bones read, and which to send.
//! - [`bones`]: which of a rig's bones the game drives itself, learned from its own steps.
//! - [`target`]: what a stand-in's skeleton shows, and writing it.
//! - [`hooks`]: the two entries in the game's frame where the pose is built.
//! - [`clips`]: the clips a body plays, read and held.
//! - [`limp`]: a ped made to go limp for a time, and whether this build can.
//! - [`math`]: turns and places.
//!
//! Nothing is patched unless the framework calls [`install`] at attach; nothing is read or
//! written in a hook until it calls [`enable`].

pub mod bones;
pub mod clips;
mod hooks;
pub mod limp;
pub mod math;
pub mod sample;
pub mod skeleton;
pub mod target;

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::image::{HEAP, Image};

/// The hooks do their work (else they pass every call through).
static ENABLED: AtomicBool = AtomicBool::new(false);
/// What [`install`] placed, once.
static INSTALLED: OnceLock<Report> = OnceLock::new();

/// What [`install`] placed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The pose hooks the runtime refused, by name: with any, no pose is shown.
    pub refused: Vec<&'static str>,
    /// The clips' entries were written.
    pub clips: bool,
}

impl Report {
    /// Whether stand-ins can be shown poses.
    pub fn poses(&self) -> bool {
        self.refused.is_empty()
    }
}

/// Place the hooks. Only while the runtime attaches the framework; once.
pub fn install(image: &Image) -> &'static Report {
    INSTALLED.get_or_init(|| Report {
        refused: hooks::install(image),
        clips: clips::install(image),
    })
}

/// What [`install`] placed; none before it ran.
pub fn installed() -> Option<&'static Report> {
    INSTALLED.get()
}

/// Turn the hooks' work on or off. Off: every target and watch is dropped.
pub fn enable(on: bool) {
    ENABLED.store(on, Ordering::Release);
    if !on {
        target::set(Default::default());
        bones::watch(Default::default());
    }
}

/// Whether the hooks do their work.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

/// How many times the hooks wrote a stand-in's pose: in the step, in the compose, in all.
pub fn writes() -> (usize, usize, usize) {
    (
        hooks::DRIVEN.load(Ordering::Relaxed),
        hooks::COMPOSED.load(Ordering::Relaxed),
        target::WRITTEN.load(Ordering::Relaxed),
    )
}

#[repr(C)]
struct SkeletonOf {
    lock: u64,
    acquire: u64,
    release: u64,
    function: u64,
    ped: u64,
    result: u64,
}

unsafe extern "C" fn skeleton_call(argument: *mut std::ffi::c_void) {
    // SAFETY: `argument` is a `SkeletonOf` on `skeleton_of`'s stack, its functions the game's.
    unsafe {
        let call = &mut *argument.cast::<SkeletonOf>();
        let lock: unsafe extern "C" fn(u64) = std::mem::transmute(call.acquire as usize);
        let unlock: unsafe extern "C" fn(u64) = std::mem::transmute(call.release as usize);
        let function: unsafe extern "C" fn(u64) -> u64 =
            std::mem::transmute(call.function as usize);
        lock(call.lock);
        call.result = function(call.ped);
        unlock(call.lock);
    }
}

/// The skeleton of the ped at `ped` (an entity address, `crate::hooks::entity_address`),
/// through the game's own getter under its native lock; none when the getter is not this
/// build's or gives none.
///
/// # Safety
/// On the game's main thread, from the frame tick; `ped` is a live ped found this frame.
pub unsafe fn skeleton_of(image: &Image, ped: u64) -> Option<u64> {
    if image.read::<{ skeleton::SKELETON_OF_ENTRY.len() }>(image.at(skeleton::SKELETON_OF))
        != Some(skeleton::SKELETON_OF_ENTRY)
    {
        return None;
    }
    let mut call = SkeletonOf {
        lock: image.at(crate::lock::SCRIPT_LOCK),
        acquire: image.at(crate::lock::ACQUIRE),
        release: image.at(crate::lock::RELEASE),
        function: image.at(skeleton::SKELETON_OF),
        ped,
        result: 0,
    };
    let before = crate::lock::state(image);
    // SAFETY: the caller's promise; `call` lives on this frame through the call. A fault ends
    // the call through the guard, and then the game: it faulted holding the native lock.
    if let Err(fault) = unsafe { crate::guard::call(skeleton_call, (&raw mut call).cast()) } {
        crate::natives::fault_checked(image, None, before, fault);
        return None;
    }
    HEAP.contains(&call.result).then_some(call.result)
}
