// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The allocations of draining the runtime, counted by a global allocator. A test binary of its
//! own with one test, and only the counting thread's allocations are counted, so nothing else
//! running meanwhile changes the count.

use romevi_script::{Outbound, Runtime};
use romevi_session::resource::{self, cache::CachedResource};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

/// The system allocator, counting the allocations and reallocations of the thread that asks.
struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Whether this thread's allocations are counted.
    static COUNTED: Cell<bool> = const { Cell::new(false) };
}

fn note_allocation() {
    // `try_with`: an allocation while the thread's locals are torn down is not counted.
    if COUNTED.try_with(Cell::get).unwrap_or(false) {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    }
}

// SAFETY: every call goes to `System` with the caller's arguments unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        // SAFETY: the caller's contract is `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        // SAFETY: the caller's contract is `System`'s.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note_allocation();
        // SAFETY: the caller's contract is `System`'s.
        unsafe { System.realloc(pointer, layout, new_size) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract is `System`'s.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The allocations `work` makes on this thread.
fn allocations_in(work: impl FnOnce()) -> usize {
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    COUNTED.set(true);
    work();
    COUNTED.set(false);
    ALLOCATIONS.load(Ordering::Relaxed) - before
}

/// A budget no tick of these small scripts runs out of.
const AMPLE_BUDGET: Duration = Duration::from_secs(3600);
/// The lines each talking resource prints a turn.
const LINES_PER_TURN: usize = 8;
/// The resources that talk.
const TALKERS: [&str; 3] = ["alpha", "mike", "zulu"];
/// Turns before the count starts: the resources' threads start, the buffer grows.
const WARM_UP_TURNS: u64 = 2;
/// Turns counted.
const COUNTED_TURNS: u64 = 16;
/// A tick every 10 ms of the runtime's clock.
const TICK_STEP: Duration = Duration::from_millis(10);

fn talker(name: &str) -> CachedResource {
    let script = format!(
        "Thread.Create(function() while true do Thread.Wait(0) \
         for line = 1, {LINES_PER_TURN} do print('{name} ' .. line) end end end)"
    );
    let files: BTreeMap<String, Vec<u8>> = BTreeMap::from([
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']".to_vec(),
        ),
        ("main.lua".to_owned(), script.into_bytes()),
    ]);
    CachedResource {
        info: resource::ResourceInfo {
            name: name.into(),
            version_hash: resource::cache::version_hash(&files),
        },
        files,
    }
}

fn talking() -> Runtime {
    let mut runtime = Runtime::new();
    for name in TALKERS {
        runtime.start(&talker(name)).unwrap();
    }
    runtime
}

/// What a host does with the turn's output: reads every item, then lets it go.
fn carry(items: &mut Vec<Outbound>) -> usize {
    let mut lines = 0;
    for item in items.drain(..) {
        if let Outbound::Log { .. } = item {
            lines += 1;
        }
    }
    lines
}

/// Turns of the same output: the allocations of each turn's drain, after the warm-up.
fn drain_allocations(drain: &mut dyn FnMut(&mut Runtime, &mut Vec<Outbound>)) -> Vec<usize> {
    let mut runtime = talking();
    let mut buffer = Vec::new();
    let mut counts = Vec::new();
    for turn in 1..=WARM_UP_TURNS + COUNTED_TURNS {
        runtime.tick(TICK_STEP * turn as u32, AMPLE_BUDGET);
        let allocations = allocations_in(|| drain(&mut runtime, &mut buffer));
        let lines = carry(&mut buffer);
        if turn > WARM_UP_TURNS {
            let errors = &runtime.errors;
            assert_eq!(
                lines,
                TALKERS.len() * LINES_PER_TURN,
                "turn {turn}: {errors:?}"
            );
            counts.push(allocations);
        }
    }
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    counts
}

#[test]
fn a_kept_buffer_drains_steady_turns_without_allocating() {
    let into_kept = drain_allocations(&mut |runtime, buffer| runtime.drain_into(buffer));
    let new_each_turn = drain_allocations(&mut |runtime, buffer| buffer.extend(runtime.drain()));
    eprintln!(
        "allocations per drain over {COUNTED_TURNS} steady turns of {} items: \
         drain_into a kept buffer {into_kept:?}, drain {new_each_turn:?}",
        TALKERS.len() * LINES_PER_TURN
    );
    assert!(into_kept.iter().all(|&count| count == 0), "{into_kept:?}");
    assert!(
        new_each_turn.iter().all(|&count| count >= 1),
        "{new_each_turn:?}"
    );
}
