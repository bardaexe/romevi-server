// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026; uses the ported guard pieces (`sites.rs`,
// `code.rs`).

//! The engine's guards: crashes of the game's own engine code (lists, references, queues,
//! arrays) found in crash reports and checked against this build, each in its own file. Put in
//! after the guards of `sites.rs`, the same way. Two of them drop what would overflow and count
//! it, in [`COUNTERS`] u64 of memory of their own that live as long as the process (a stub
//! outlives a reload of the framework, so it cannot count in the framework's statics); a reload
//! finds the same memory again through [`COUNTERS_VARIABLE`].

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::code::JUMP_LEN;
use super::sites::Site;
use super::{
    commands, creation, dependencies, instances, listeners, missing_parts, new_object, ped_arrays,
    streams,
};

/// The counters: commands the deferred command queue dropped, ids the pending-creation sets
/// dropped ([`OWN_COUNTERS`]), then what each guard of `missing_parts` caught.
pub(crate) const COUNTERS: usize = OWN_COUNTERS + missing_parts::COUNTED;
/// The engine's own counters, first in the memory.
pub(crate) const OWN_COUNTERS: usize = 2;
/// The smallest memory the system hands out (a page): an earlier load's counters, made with
/// fewer of them, are on a page of their own, so the later counters fit there too.
const PAGE: usize = 0x1000;
const _: () = assert!(COUNTERS * size_of::<u64>() <= PAGE);
const COMMANDS_DROPPED: usize = 0;
const IDS_DROPPED: usize = 1;

/// The process's environment variable that holds the counters' address, for a reload of the
/// framework: the stubs that are in from before count there.
pub const COUNTERS_VARIABLE: &str = "ROMEVI_GUARD_COUNTERS";

/// Why the two counting guards are not in, when there is no memory for their counters.
pub(crate) const NO_COUNTERS: &str = "no memory for its counter";

/// The two counting guards' names, for the log when they are left out.
pub(crate) const COUNTING: [&str; 2] = [COMMAND_QUEUE, PENDING_SET];

pub(crate) const LISTENER_FIRST: &str = "listener-list-first";
pub(crate) const LISTENER_SECOND: &str = "listener-list-second";
pub(crate) const DEPENDENCY: &str = "dependency-walk-empty-slot";
pub(crate) const INSTANCE_MISSING: &str = "instance-reference-missing";
pub(crate) const INSTANCE_CALLERS: &str = "instance-reference-callers";
pub(crate) const INSTANCE_RELEASE: &str = "instance-release-null";
pub(crate) const STREAM: &str = "stream-reference-dead-handle";
pub(crate) const COMMAND_QUEUE: &str = "deferred-command-queue-full";
pub(crate) const PED_FIRST: &str = "ped-array-first";
pub(crate) const PED_SECOND: &str = "ped-array-second";
pub(crate) const PENDING_SET: &str = "pending-creation-set-full";
/// Put in by changing where two calls go, not over the code (`new_object`, `super::install`).
pub(crate) const NEW_OBJECT: &str = "new-object-component-copy";

/// Where each engine guard's crash was, by the guard's name: the offset from the image base the
/// game faulted at before the guard (for the crash catalogue and the framework's log).
pub const CRASHES: [(&str, u64); 12] = [
    (LISTENER_FIRST, listeners::FIRST_AT as u64),
    (LISTENER_SECOND, listeners::SECOND_AT as u64),
    (DEPENDENCY, dependencies::SLOT_AT as u64),
    (INSTANCE_MISSING, instances::FAST_RAISE as u64),
    (INSTANCE_CALLERS, instances::CALLER_AT as u64),
    (INSTANCE_RELEASE, instances::RELEASE_AT as u64),
    (STREAM, streams::DEAD_READ as u64),
    (COMMAND_QUEUE, commands::FULL_TRAP as u64),
    (PED_FIRST, ped_arrays::TYPE_CHECK_CALL as u64),
    (PED_SECOND, ped_arrays::TYPE_CHECK_CALL as u64),
    (PENDING_SET, creation::INSERT_AT as u64),
    (NEW_OBJECT, new_object::FAULT as u64),
];

/// Where the counters are once the guards are in; 0 before.
static COUNTERS_AT: AtomicUsize = AtomicUsize::new(0);

/// What the counting guards dropped since the game started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dropped {
    /// Commands the deferred command queue had no room for.
    pub commands: u64,
    /// Entities the game was asked to create while its pending-creation set was full.
    pub creations: u64,
}

/// What the counting guards dropped; all 0 when they are not in.
pub fn dropped() -> Dropped {
    let at = COUNTERS_AT.load(Ordering::Acquire);
    if at == 0 {
        return Dropped::default();
    }
    // SAFETY: `at` is the counters' memory ([`COUNTERS`] u64, 8-aligned), never freed; the stubs
    // write it only with locked increments.
    let counters = unsafe { std::slice::from_raw_parts(at as *const AtomicU64, COUNTERS) };
    Dropped {
        commands: counters[COMMANDS_DROPPED].load(Ordering::Relaxed),
        creations: counters[IDS_DROPPED].load(Ordering::Relaxed),
    }
}

/// Every counter's count since the game started; none when the counters are not there.
pub(crate) fn counts() -> Vec<u64> {
    let at = COUNTERS_AT.load(Ordering::Acquire);
    if at == 0 {
        return Vec::new();
    }
    // SAFETY: as in `dropped`: the counters' memory, never freed, written only with locked
    // increments.
    let counters = unsafe { std::slice::from_raw_parts(at as *const AtomicU64, COUNTERS) };
    counters
        .iter()
        .map(|counter| counter.load(Ordering::Relaxed))
        .collect()
}

/// The counters' memory: an earlier load's, or new. 0 when there is none.
pub(crate) fn counters() -> usize {
    let at = os::counters();
    COUNTERS_AT.store(at, Ordering::Release);
    at
}

/// Every engine guard for the title at `base` (`size` bytes, where every vtable is). The two
/// counting guards only with `counters` (0: left out).
pub(crate) fn engine(base: usize, size: usize, counters: usize) -> Vec<Site> {
    let image = base..base + size;
    let mut sites = listener_sites(base, image.clone());
    sites.push(
        site(
            DEPENDENCY,
            base + dependencies::SLOT_AT,
            &dependencies::SLOT_BYTES,
            dependencies::dependency(
                base + dependencies::SLOT_RESUME,
                base + dependencies::SLOT_NEXT,
            ),
        )
        .relies_on(
            base,
            dependencies::SLOT_RESUME,
            &dependencies::SLOT_RESUME_BYTES,
        )
        .relies_on(
            base,
            dependencies::SLOT_NEXT,
            &dependencies::SLOT_NEXT_BYTES,
        ),
    );
    sites.extend(instance_sites(base));
    sites.push(stream_site(base));
    sites.extend(ped_sites(base, image));
    if counters != 0 {
        sites.extend(counting_sites(base, counters));
    }
    sites
}

/// The listener list's two loops.
fn listener_sites(base: usize, image: std::ops::Range<usize>) -> Vec<Site> {
    use listeners::*;
    let first = listener(
        &FIRST_BYTES,
        base + FIRST_RESUME,
        base + FIRST_NEXT,
        image.clone(),
    );
    let second = listener(
        &SECOND_BYTES,
        base + SECOND_RESUME,
        base + SECOND_NEXT,
        image,
    );
    vec![
        site(LISTENER_FIRST, base + FIRST_AT, &FIRST_BYTES, first)
            .relies_on(base, FIRST_RESUME, &FIRST_RESUME_BYTES)
            .relies_on(base, FIRST_NEXT, &FIRST_NEXT_BYTES),
        site(LISTENER_SECOND, base + SECOND_AT, &SECOND_BYTES, second)
            .relies_on(base, SECOND_RESUME, &SECOND_RESUME_BYTES)
            .relies_on(base, SECOND_NEXT, &SECOND_NEXT_BYTES),
    ]
}

/// The instance reference's fast path, its caller, its release.
fn instance_sites(base: usize) -> Vec<Site> {
    use instances::*;
    vec![
        site(
            INSTANCE_MISSING,
            base + FAST_AT,
            &FAST_BYTES,
            fast(base + LOOKUP, base + EXIT),
        )
        .relies_on(base, FAST_REST_AT, &FAST_REST)
        .relies_on(base, EXIT, &EXIT_BYTES),
        site(
            INSTANCE_CALLERS,
            base + CALLER_AT,
            &CALLER_BYTES,
            caller(
                base + CALLER_GLOBAL,
                base + REFERENCE,
                base + CALLER_RESUME,
                base + CALLER_EARLY,
            ),
        )
        .relies_on(base, CALLER_CALL, &CALLER_CALL_BYTES)
        .relies_on(base, CALLER_EARLY, &CALLER_EARLY_BYTES),
        site(
            INSTANCE_RELEASE,
            base + RELEASE_AT,
            &RELEASE_BYTES,
            release(base + RELEASE_RESUME, base + RELEASE_KEEP),
        )
        .relies_on(base, RELEASE_RESUME, &RELEASE_RESUME_BYTES)
        .relies_on(base, RELEASE_KEEP, &RELEASE_KEEP_BYTES),
    ]
}

/// The stream reference's dead handle.
fn stream_site(base: usize) -> Site {
    use streams::*;
    site(
        STREAM,
        base + LIVENESS_AT,
        &LIVENESS_BYTES,
        stream(base + LIVENESS_RESUME, base + EPILOGUE),
    )
    .relies_on(base, RELEASE, &PROLOGUE_BYTES)
    .relies_on(base, LIVENESS_RESUME, &LIVENESS_RESUME_BYTES)
    .relies_on(base, EPILOGUE, &EPILOGUE_BYTES)
    .relies_on(base, DEAD_WAY, &DEAD_WAY_BYTES)
}

/// The ped array's two loops.
fn ped_sites(base: usize, image: std::ops::Range<usize>) -> Vec<Site> {
    use ped_arrays::*;
    let first = peds(
        &FIRST,
        base + FIRST_RESUME,
        base + FIRST_NEXT,
        image.clone(),
    );
    let second = peds(&SECOND, base + SECOND_RESUME, base + SECOND_NEXT, image);
    vec![
        site(PED_FIRST, base + FIRST_AT, &FIRST_BYTES, first)
            .relies_on(base, FIRST_RESUME, &FIRST_RESUME_BYTES)
            .relies_on(base, FIRST_NEXT, &FIRST_NEXT_BYTES),
        site(PED_SECOND, base + SECOND_AT, &SECOND_BYTES, second)
            .relies_on(base, SECOND_RESUME, &SECOND_RESUME_BYTES)
            .relies_on(base, SECOND_NEXT, &SECOND_NEXT_BYTES),
    ]
}

/// The two guards that drop and count: the command queue, the pending-creation sets.
fn counting_sites(base: usize, counters: usize) -> Vec<Site> {
    let counter = |index: usize| counters + index * size_of::<u64>();
    vec![
        site(
            COMMAND_QUEUE,
            base + commands::ENTRY_AT,
            &commands::ENTRY_BYTES,
            commands::queue(base + commands::ENTRY_RESUME, counter(COMMANDS_DROPPED)),
        )
        .relies_on(base, commands::ENTRY_RESUME, &commands::ENTRY_RESUME_BYTES)
        .relies_on(base, commands::FULL_TEST, &commands::FULL_TEST_BYTES),
        site(
            PENDING_SET,
            base + creation::INSERT_AT,
            &creation::INSERT_BYTES,
            creation::insert(
                base + creation::LOOKUP,
                base + creation::INSERT_RESUME,
                base + creation::INSERT_EXIT,
                counter(IDS_DROPPED),
            ),
        )
        .relies_on(base, creation::LOOKUP, &creation::LOOKUP_BYTES)
        .relies_on(
            base,
            creation::INSERT_RESUME,
            &creation::INSERT_RESUME_BYTES,
        )
        .relies_on(base, creation::INSERT_EXIT, &creation::INSERT_EXIT_BYTES),
    ]
}

/// One guard over `expect` at `at`.
fn site(name: &'static str, at: usize, expect: &[u8], stub: Vec<u8>) -> Site {
    Site {
        name,
        at,
        expect: expect.to_vec(),
        len: expect.len().max(JUMP_LEN),
        stub,
        context: Vec::new(),
    }
}

/// The bytes at `at` (relative to `base`) that a guard's stub relies on.
trait ReliesOn {
    fn relies_on(self, base: usize, at: usize, bytes: &[u8]) -> Self;
}

impl ReliesOn for Site {
    fn relies_on(mut self, base: usize, at: usize, bytes: &[u8]) -> Self {
        self.context.push((base + at, bytes.to_vec()));
        self
    }
}

/// The name of every guard the attach tries (`super::install`): the lists of `sites.rs`,
/// these and the gearbox natives', for the crash catalogue's test. The lists are built over a
/// made-up image: only their names are read.
#[cfg(test)]
pub(crate) fn every_site_name() -> Vec<&'static str> {
    /// A made-up image: base, size, and the address given for the helpers and counters.
    const BASE: usize = 0x1_4000_0000;
    const SIZE: usize = 0xB06_D000;
    const MEMORY: usize = 0x7FF0_0000_0000;
    let helpers = super::sites::Helpers {
        sleep: MEMORY,
        locks: MEMORY,
    };
    super::sites::first(BASE)
        .into_iter()
        .chain(super::sites::later(BASE, &helpers))
        .chain(engine(BASE, SIZE, MEMORY))
        .chain(super::gearbox::gearbox(BASE))
        .chain(super::ped_health::ped_health(BASE))
        .chain(missing_parts::sites(BASE, SIZE, MEMORY, MEMORY))
        .map(|site| site.name)
        .chain(["target-scan list", NEW_OBJECT])
        .collect()
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use super::{COUNTERS, COUNTERS_VARIABLE};
    use crate::guards::kernel::{self, READWRITE};

    /// The counters an earlier load of the framework made, or new zeroed memory of their own,
    /// never freed, its address left in the process's environment for a later load.
    pub(super) fn counters() -> usize {
        let earlier = std::env::var(COUNTERS_VARIABLE)
            .ok()
            .and_then(|text| usize::from_str_radix(&text, 16).ok())
            .filter(|&at| at != 0);
        if let Some(at) = earlier {
            return at;
        }
        let at = kernel::allocate(COUNTERS * size_of::<u64>(), READWRITE) as usize;
        if at != 0 {
            // SAFETY: setting the environment is always safe on Windows (the standard library's
            // own documentation of `set_var`), with or without other threads.
            unsafe { std::env::set_var(COUNTERS_VARIABLE, format!("{at:x}")) };
        }
        at
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    pub(super) fn counters() -> usize {
        0
    }
}
