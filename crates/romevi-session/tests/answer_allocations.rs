// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The allocations of writing a view's datagrams, counted by a global allocator. A test binary
//! of its own with one test, and only the counting thread's allocations are counted, so nothing
//! else running meanwhile changes the count.

use romevi_session::{
    FRAME_LIMIT,
    datagram::{self, Answer, CHUNK, MOTION, Packet},
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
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

/// The number of the sync the answers answer: any.
const SEQUENCE: u32 = 4321;

/// The views' lengths: empty, one byte, around each part's edge, and the largest frame.
fn lengths() -> Vec<usize> {
    let mut lengths = vec![0, 1];
    for parts in 1..=FRAME_LIMIT / CHUNK {
        let edge = parts * CHUNK;
        lengths.extend([edge - 1, edge, edge + 1]);
    }
    lengths.push(FRAME_LIMIT);
    lengths
}

/// The bytes of a test view repeat after this many: a prime below 256, so they repeat out of
/// step with the parts.
const BYTE_CYCLE: usize = 251;

/// A view of `length` bytes that differ from part to part.
fn view(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| (index % BYTE_CYCLE) as u8)
        .collect()
}

/// A view's datagrams as the server wrote them before they shared one buffer: a list of the
/// chunks, a new datagram for each, and a list of those.
fn parts_each_new(view: &[u8]) -> Vec<Vec<u8>> {
    let chunks: Vec<&[u8]> = if view.is_empty() {
        vec![&[]]
    } else {
        view.chunks(CHUNK).collect()
    };
    let count = u8::try_from(chunks.len()).unwrap_or(u8::MAX);
    chunks
        .into_iter()
        .enumerate()
        .map(|(part, payload)| {
            datagram::encode(&Packet {
                lane: MOTION,
                response: true,
                sequence: SEQUENCE,
                part: u8::try_from(part).unwrap_or(u8::MAX),
                count,
                payload,
            })
        })
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn a_kept_answer_writes_every_view_without_allocating_and_byte_equal() {
    let views: Vec<Vec<u8>> = lengths().into_iter().map(view).collect();
    let mut answer = Answer::default();
    // The buffer grows once, to the largest answer.
    answer.write(MOTION, SEQUENCE, &view(FRAME_LIMIT)).unwrap();
    let mut kept = Vec::new();
    let mut each_new = Vec::new();
    for view in &views {
        kept.push(allocations_in(|| {
            answer.write(MOTION, SEQUENCE, view).unwrap();
        }));
        let mut old = Vec::new();
        each_new.push(allocations_in(|| old = parts_each_new(view)));
        let written: Vec<&[u8]> = answer.parts().collect();
        assert_eq!(written, old, "a view of {} bytes", view.len());
    }
    eprintln!(
        "allocations per answer for views of {:?} bytes: a kept answer {kept:?}, \
         a new datagram for each part {each_new:?}",
        lengths()
    );
    assert!(kept.iter().all(|&count| count == 0), "{kept:?}");
    // A list of the chunks, one datagram for each, and the list of those.
    assert!(
        views
            .iter()
            .zip(&each_new)
            .all(|(view, &count)| count >= view.len().div_ceil(CHUNK).max(1) + 2),
        "{each_new:?}"
    );
}
