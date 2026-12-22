// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A long session of natives: the memory calls take does not grow.
//!
//! Every call is laid out in one fixed scratch arena and gives it back when it ends; whatever
//! else a call allocates (the results it returns) is freed with it. This runs a million calls of
//! every shape the table has (strings, buffers the native fills, `Any` strings and floats,
//! vectors, entities) and checks that the arena is empty after each, that the most one call
//! used never changes after the first round, and that the process's live heap is where it was.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use romevi_natives::{SCRATCH_BYTES, Scratch};
use serde_json::{Value, json};

/// Counts the bytes allocated and not yet freed.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is passed to the system allocator unchanged; only the count is added.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's promise, passed on.
        let block = unsafe { System.alloc(layout) };
        if !block.is_null() {
            LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(block, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as above.
        let block = unsafe { System.alloc_zeroed(layout) };
        if !block.is_null() {
            LIVE.fetch_add(layout.size(), Ordering::Relaxed);
        }
        block
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: as above.
        let moved = unsafe { System.realloc(block, layout, size) };
        if !moved.is_null() {
            LIVE.fetch_add(size, Ordering::Relaxed);
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        }
        moved
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const CALLS: usize = 1_000_000;

#[test]
fn a_million_calls_use_the_memory_of_the_first_thousand() {
    let table = romevi_natives::table();
    let long = "x".repeat(romevi_natives::MAX_TEXT);
    let entity = json!("00000000000000010000000000000002");
    // Calls of every shape, laid out as a server script's would be.
    let shapes: Vec<(&romevi_natives::Native, Vec<Value>)> = [
        (
            "SET_ENTITY_COORDS_NO_OFFSET",
            vec![entity.clone(), json!(1.5), json!(2), json!(3)],
        ),
        ("SET_ENTITY_HEALTH", vec![entity.clone(), json!(-1)]),
        ("PRINTSTRING", vec![json!(long)]),
        ("GET_ENTITY_COORDS", vec![entity.clone(), json!(true)]),
        ("REQUEST_MODEL", vec![json!(0x1234_5678_9ABC_DEF0u64)]),
        (
            "NETWORK_ARE_HANDLES_THE_SAME",
            vec![json!({"out": 4}), json!({"out": "int"})],
        ),
        (
            "_CREATE_LOCALIZED_TEXT_FROM_LABEL_WITH_ARG",
            vec![json!(7), json!(0), json!(0.25)],
        ),
        ("GET_MODEL_DIMENSIONS", vec![json!(7)]),
        (
            "GET_MODEL_DIMENSIONS",
            vec![json!(7), json!({"out": 32}), json!({"out": "vector3"})],
        ),
    ]
    .into_iter()
    .map(|(name, given)| {
        let native = table.find(name).unwrap_or_else(|| panic!("{name}"));
        let wire = romevi_natives::prepare(native, &given).unwrap_or_else(|e| panic!("{e}"));
        (native, wire)
    })
    .collect();
    // And the largest call any native allows: every string at its longest, every buffer at
    // its largest.
    let largest = table
        .all()
        .iter()
        .filter(|n| n.refusal().is_none())
        .max_by_key(|n| n.scratch_bytes())
        .unwrap();
    let given: Vec<Value> = largest
        .parameters
        .iter()
        .map(|p| match (p.written, p.kind) {
            ("Any" | "const char*" | "ScriptString", _) => json!(long),
            (_, romevi_natives::Kind::Pointer(_)) => json!({"out": 32}),
            (_, romevi_natives::Kind::Guid) => Value::Null,
            (_, romevi_natives::Kind::Vector) => json!({"x": 0.0, "y": 0.0, "z": 0.0}),
            _ => json!(0),
        })
        .collect();
    let mut shapes = shapes;
    shapes.push((largest, romevi_natives::prepare(largest, &given).unwrap()));

    let mut scratch = Scratch::heap(SCRATCH_BYTES);
    let run = |calls: usize, scratch: &mut Scratch| {
        let mut returned = 0usize;
        for index in 0..calls {
            let (native, wire) = &shapes[index % shapes.len()];
            let mut call = romevi_natives::marshal(native, wire, scratch).unwrap();
            // What a native does: fill its results (the buffers are read back with them).
            let (args, count, results) = call.buffers();
            results[0] = index as u64;
            results[1] = args[..count].iter().fold(0, |sum, cell| sum ^ cell);
            returned += call.results().len();
            drop(call);
            assert_eq!(scratch.used(), 0, "call {index} kept memory");
        }
        returned
    };

    run(1_000, &mut scratch);
    let heap = LIVE.load(Ordering::Relaxed);
    let peak = scratch.peak();
    let returned = run(CALLS, &mut scratch);
    let after = LIVE.load(Ordering::Relaxed);
    println!(
        "{CALLS} native calls ({returned} results): scratch {} of {} bytes at most, after the \
         first thousand calls and after all ({} bytes); live heap {heap} bytes before, {after} \
         after",
        peak,
        scratch.capacity(),
        scratch.peak(),
    );
    assert_eq!(scratch.peak(), peak, "one call's most never grows");
    assert!(peak <= SCRATCH_BYTES);
    // The test harness may allocate a little on its own thread; calls add nothing that stays.
    assert!(
        after.abs_diff(heap) <= 1024,
        "the live heap went from {heap} to {after} bytes"
    );
}
