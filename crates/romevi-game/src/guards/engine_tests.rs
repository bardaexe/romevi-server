// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the engine's guards (`engine.rs`).

//! The engine guards' stubs, run: each behind a stand-in for the game's code before it (a
//! wrapper that sets the registers and the frame the stub finds there) and with stand-ins for
//! where it goes on (the game's way on, the way out it takes instead), then called with present,
//! missing and broken objects.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::code::jump;
use super::kernel;
use super::{
    commands, creation, dependencies, instances, listeners, new_object, ped_arrays, streams,
};

/// The harness's memory, and where in it the wrapper, the two ways on and the stub are.
const SIZE: usize = 4096;
const WAY_ON: usize = 0x100;
const WAY_OUT: usize = 0x200;
const STUB: usize = 0x300;

/// `mov rax,-1`: what the stand-ins of a way out answer.
const ANSWER_SKIPPED: [u8; 7] = [0x48, 0xC7, 0xC0, 0xFF, 0xFF, 0xFF, 0xFF];
const SKIPPED: u64 = u64::MAX;

struct Harness(*mut u8);

impl Drop for Harness {
    fn drop(&mut self) {
        // SAFETY: the harness's own memory; nothing runs in it once the test is done.
        unsafe { kernel::free(self.0) };
    }
}

impl Harness {
    /// `wrapper`, then a jump to the stub `make` writes for the way on and the way out.
    fn new(
        wrapper: &[u8],
        on: &[u8],
        out: &[u8],
        make: impl FnOnce(usize, usize) -> Vec<u8>,
    ) -> Self {
        let at = kernel::allocate(SIZE, kernel::EXECUTE_READWRITE);
        assert!(!at.is_null());
        let harness = Self(at);
        let address = at as usize;
        let stub = make(address + WAY_ON, address + WAY_OUT);
        let wrapper = [wrapper, &jump(address + STUB)].concat();
        for (offset, bytes) in [
            (0, &wrapper),
            (WAY_ON, &on.to_vec()),
            (WAY_OUT, &out.to_vec()),
        ]
        .into_iter()
        .chain([(STUB, &stub)])
        {
            assert!(offset + bytes.len() <= SIZE);
            // SAFETY: inside the harness's own memory, checked above.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.add(offset), bytes.len()) };
        }
        kernel::flush(at, SIZE);
        harness
    }

    /// The wrapper called with four arguments.
    fn call(&self, a: usize, b: usize, c: usize, d: usize) -> u64 {
        // SAFETY: the wrapper and the stub are code written for this call's arguments.
        let run: extern "system" fn(usize, usize, usize, usize) -> u64 =
            unsafe { std::mem::transmute(self.0) };
        run(a, b, c, d)
    }
}

/// A vtable "inside the image" for the tests: the image is this table.
static VTABLE: [usize; 2] = [0, 0x1234];

fn image() -> std::ops::Range<usize> {
    let at = VTABLE.as_ptr() as usize;
    at..at + size_of_val(&VTABLE)
}

#[test]
fn a_listener_that_is_gone_is_passed_by() {
    let outside = [0usize, 0x9999];
    let good = [VTABLE.as_ptr() as usize];
    let foreign = [outside.as_ptr() as usize];
    let misaligned = good.as_ptr() as usize + 1;
    let list = [
        good.as_ptr() as usize,
        0,
        misaligned,
        foreign.as_ptr() as usize,
    ];
    let holder = [list.as_ptr() as usize];
    let empty = [0usize];
    // First loop: rdi the holder, r15 the index.
    let first = Harness::new(
        &[0x57, 0x41, 0x57, 0x48, 0x89, 0xCF, 0x49, 0x89, 0xD7],
        &[0x41, 0x5F, 0x5F, 0xC3],
        &[&ANSWER_SKIPPED[..], &[0x41, 0x5F, 0x5F, 0xC3]].concat(),
        |on, next| listeners::listener(&listeners::FIRST_BYTES, on, next, image()),
    );
    // Second loop: rbx the index.
    let second = Harness::new(
        &[0x57, 0x53, 0x48, 0x89, 0xCF, 0x48, 0x89, 0xD3],
        &[0x5B, 0x5F, 0xC3],
        &[&ANSWER_SKIPPED[..], &[0x5B, 0x5F, 0xC3]].concat(),
        |on, next| listeners::listener(&listeners::SECOND_BYTES, on, next, image()),
    );
    for harness in [&first, &second] {
        let run = |holder: &[usize; 1], index| harness.call(holder.as_ptr() as usize, index, 0, 0);
        assert_eq!(run(&holder, 0), 0x1234, "the slot of a listener's vtable");
        assert_eq!(run(&holder, 1), SKIPPED, "a null entry");
        assert_eq!(run(&holder, 2), SKIPPED, "an entry not aligned");
        assert_eq!(run(&holder, 3), SKIPPED, "a vtable outside the image");
        assert_eq!(run(&empty, 0), SKIPPED, "no list");
    }
}

#[test]
fn an_empty_dependency_slot_is_passed_by_and_a_full_one_counted_down() {
    // rsi the entity, rcx the slot's offset; on: the decrement's ZF as `jne` reads it.
    let harness = Harness::new(
        &[0x56, 0x48, 0x89, 0xCE, 0x48, 0x89, 0xD1],
        &[0x0F, 0x95, 0xC0, 0x0F, 0xB6, 0xC0, 0x5E, 0xC3],
        &[0xB8, 2, 0, 0, 0, 0x5E, 0xC3],
        dependencies::dependency,
    );
    let mut dependant = [0u16; 0x200 / 2];
    let count = 0x1FE / 2;
    dependant[count] = 2;
    let mut entity = [0usize; 0x180 / 8 + 2];
    entity[0x178 / 8] = dependant.as_mut_ptr() as usize;
    let at = entity.as_ptr() as usize;
    let read = |dependant: &[u16]| unsafe { std::ptr::read_volatile(&dependant[count]) };
    assert_eq!(harness.call(at, 0, 0, 0), 1, "counted down, not zero yet");
    assert_eq!(read(&dependant), 1);
    assert_eq!(harness.call(at, 0, 0, 0), 0, "zero: queued");
    assert_eq!(read(&dependant), 0);
    assert_eq!(harness.call(at, 8, 0, 0), 2, "an empty slot: the next one");
}

extern "system" fn found_by_key(key: usize, out: *mut usize, _: usize, _: usize) {
    // SAFETY: `out` is the frame's slot the fast path passes.
    unsafe { out.write(key) };
}

#[test]
fn a_missing_instance_is_answered_without_a_raise() {
    // push rbx; push rsi; sub rsp,88h; mov [rsp+20h],rcx: the frame's key.
    let wrapper = [
        0x53, 0x56, 0x48, 0x81, 0xEC, 0x88, 0, 0, 0, 0x48, 0x89, 0x4C, 0x24, 0x20,
    ];
    // The exit: mov rax,rbx; add rsp,88h; pop rsi; pop rbx; ret.
    let exit = [
        0x48, 0x89, 0xD8, 0x48, 0x81, 0xC4, 0x88, 0, 0, 0, 0x5E, 0x5B, 0xC3,
    ];
    let harness = Harness::new(&wrapper, &[0xCC], &exit, |_, exit| {
        instances::fast(found_by_key as *const () as usize, exit)
    });
    let mut instance = [0u16; 0x40 / 2];
    let at = instance.as_mut_ptr() as usize;
    assert_eq!(harness.call(at, 0, 0, 0), at as u64);
    assert_eq!(unsafe { std::ptr::read_volatile(&instance[0x3A / 2]) }, 1);
    assert_eq!(harness.call(0, 0, 0, 0), 0, "none: the null, no raise");
}

static GLOBAL: AtomicUsize = AtomicUsize::new(0);
extern "system" fn reference_of(key: usize) -> usize {
    key
}

#[test]
fn a_caller_given_no_instance_leaves_early() {
    // push rsi; sub rsp,20h: the caller's frame.
    let end = [0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3];
    let harness = Harness::new(
        &[0x56, 0x48, 0x83, 0xEC, 0x20],
        &end,
        &[&ANSWER_SKIPPED[..], &end].concat(),
        |on, early| {
            let global = GLOBAL.as_ptr() as usize;
            instances::caller(global, reference_of as *const () as usize, on, early)
        },
    );
    let mut object = [0u8; 0x1C0];
    let at = object.as_mut_ptr() as usize;
    GLOBAL.store(0x5000, Ordering::SeqCst);
    assert_eq!(harness.call(at, 0, 0, 0), 0x5000, "on to the setter");
    GLOBAL.store(0, Ordering::SeqCst);
    assert_eq!(harness.call(at, 0, 0, 0), SKIPPED, "no instance");
    // SAFETY: the test's own object, through the pointer the stub was given.
    unsafe { (at as *mut u8).add(0x1B9).write_volatile(8) };
    GLOBAL.store(0x5000, Ordering::SeqCst);
    assert_eq!(harness.call(at, 0, 0, 0), SKIPPED, "the caller's own flag");
}

#[test]
fn a_null_released_is_let_go() {
    // Freed (on): 1; kept: 2.
    let harness = Harness::new(
        &[],
        &[0xB8, 1, 0, 0, 0, 0xC3],
        &[0xB8, 2, 0, 0, 0, 0xC3],
        instances::release,
    );
    let mut instance = [0u16; 0x40 / 2];
    instance[0x3A / 2] = 2;
    let at = instance.as_mut_ptr() as usize;
    harness.call(at, 1, 0, 0);
    assert_eq!(unsafe { std::ptr::read_volatile(&instance[0x3A / 2]) }, 1);
    assert_eq!(harness.call(at, 1, 0, 0), 1, "the last reference, freed");
    // SAFETY: the test's own instance, through the pointer the stub was given.
    unsafe { (at as *mut u16).add(0x3A / 2).write_volatile(1) };
    assert_eq!(harness.call(at, 0, 0, 0), 2, "the last reference, kept");
    harness.call(0, 1, 0, 0);
}

#[test]
fn a_dead_stream_handle_is_marked_empty() {
    // The function's prologue, then rsi the table, eax the index, ZF from r8 (0: live).
    let wrapper = [
        &streams::PROLOGUE_BYTES[..],
        &[0x48, 0x89, 0xCE, 0x44, 0x89, 0xC8, 0x4D, 0x85, 0xC0],
    ]
    .concat();
    let live = [&[0x89, 0xE8][..], &streams::EPILOGUE_BYTES].concat();
    let dead = [&ANSWER_SKIPPED[..], &streams::EPILOGUE_BYTES].concat();
    let harness = Harness::new(&wrapper, &live, &dead, streams::stream);
    let entries = [0u32, 0, 0, 0, 0, 77, 0, 0];
    let table = [entries.as_ptr() as usize, 16];
    let mut handle = [7u32];
    let at = table.as_ptr() as usize;
    let cell = handle.as_mut_ptr() as usize;
    assert_eq!(harness.call(at, cell, 0, 1), 77, "live: the entry read");
    assert_eq!(handle[0], 7);
    assert_eq!(
        harness.call(at, cell, 1, 1),
        SKIPPED,
        "dead: the function left"
    );
    assert_eq!(
        unsafe { std::ptr::read_volatile(&handle[0]) },
        streams::EMPTY_HANDLE
    );
}

#[test]
fn a_full_command_queue_drops_and_counts() {
    // After the entry: mov rax,rdx and the function's epilogue (the command is still in rdx).
    let on = [
        0x48, 0x89, 0xD0, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5E, 0xC3,
    ];
    let dropped = AtomicU64::new(0);
    let harness = Harness::new(&[], &on, &[0xCC], |on, _| {
        commands::queue(on, dropped.as_ptr() as usize)
    });
    // The header: commands, then read, write, committed, capacity.
    let header = |read: u16, write: u16, capacity: u16| -> [u16; 12] {
        [0, 0, 0, 0, 0, 0, 0, 0, read, write, write, capacity]
    };
    let run = |header: &[u16; 12]| harness.call(header.as_ptr() as usize, 0xC0DE, 0, 0);
    assert_eq!(run(&header(0, 2, 4)), 0xC0DE, "room: queued");
    assert_eq!(run(&header(0, 3, 4)), u64::from(commands::NO_SLOT), "full");
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
    assert_eq!(run(&header(2, 1, 4)), u64::from(commands::NO_SLOT));
    assert_eq!(run(&header(0, 0, 0)), 0xC0DE, "no capacity: the game's own");
    assert_eq!(dropped.load(Ordering::SeqCst), 2);
}

#[test]
fn a_ped_that_is_gone_is_passed_by() {
    // sub rsp,68h; [rsp+58h] the array; the index in the loop's register.
    let frame = [0x48, 0x83, 0xEC, 0x68, 0x48, 0x89, 0x4C, 0x24, 0x58];
    let end = [0x48, 0x83, 0xC4, 0x68, 0x41, 0x5C, 0x41, 0x5E, 0xC3];
    let make = |each: &'static ped_arrays::Loop, index: [u8; 3], entry: [u8; 3]| {
        Harness::new(
            &[&[0x41, 0x56, 0x41, 0x54][..], &frame, &index].concat(),
            &[&entry[..], &end].concat(),
            &[&ANSWER_SKIPPED[..], &end].concat(),
            move |on, next| ped_arrays::peds(each, on, next, image()),
        )
    };
    let first = make(&ped_arrays::FIRST, [0x49, 0x89, 0xD4], [0x4C, 0x89, 0xF0]);
    let second = make(&ped_arrays::SECOND, [0x49, 0x89, 0xD6], [0x4C, 0x89, 0xE0]);
    let outside = [0usize; 2];
    let ped = [VTABLE.as_ptr() as usize];
    let foreign = [outside.as_ptr() as usize];
    let peds = [ped.as_ptr() as usize, 0, foreign.as_ptr() as usize];
    let at = peds.as_ptr() as usize;
    for harness in [&first, &second] {
        assert_eq!(harness.call(at, 0, 0, 0), ped.as_ptr() as u64);
        assert_eq!(harness.call(at, 8, 0, 0), SKIPPED, "a null ped");
        assert_eq!(
            harness.call(at, 16, 0, 0),
            SKIPPED,
            "a vtable outside the image"
        );
        assert_eq!(harness.call(0, 0, 0, 0), SKIPPED, "no array");
    }
}

extern "system" fn index_of(id: u32, set: *const u32) -> i32 {
    // SAFETY: the test's set: capacity, count, ids.
    unsafe {
        let count = set.add(1).read_volatile() as usize;
        (0..count)
            .find(|&index| set.add(2 + index).read_volatile() == id)
            .map_or(-1, |index| index as i32)
    }
}

#[test]
fn a_full_pending_set_drops_a_new_id() {
    // The game's own append and exit after the call, as they are in the game.
    let on = [
        &creation::INSERT_RESUME_BYTES[..],
        &creation::INSERT_EXIT_BYTES,
    ]
    .concat();
    let dropped = AtomicU64::new(0);
    let harness = Harness::new(&[], &on, &creation::INSERT_EXIT_BYTES, |on, exit| {
        creation::insert(
            index_of as *const () as usize,
            on,
            exit,
            dropped.as_ptr() as usize,
        )
    });
    // Capacity 2, then a sentinel where the next set would start.
    let mut set = [2u32, 0, 0, 0, 0xFEED];
    let at = set.as_mut_ptr() as usize;
    for id in [5, 5, 6, 7] {
        harness.call(id, at, 0, 0);
    }
    let set = unsafe { std::ptr::read_volatile(&set) };
    assert_eq!(set, [2, 2, 5, 6, 0xFEED]);
    assert_eq!(dropped.load(Ordering::SeqCst), 1);
}

extern "system" fn first_of(list: *const usize) -> usize {
    // SAFETY: the test's list.
    unsafe { list.read_volatile() }
}

extern "system" fn put(target: *mut usize, source: usize) -> usize {
    // SAFETY: the test's target.
    unsafe { target.write_volatile(source) };
    1
}

#[test]
fn a_new_object_without_a_list_finds_nothing_and_gets_no_copy() {
    let lookup = Harness::new(&[], &[], &[], |_, _| {
        new_object::only_with_rcx(first_of as *const () as usize)
    });
    let list = [0xBEEFusize];
    assert_eq!(
        lookup.call(list.as_ptr() as usize, 0, 0, 0),
        0xBEEF,
        "a list is looked in"
    );
    assert_eq!(lookup.call(0, 0, 0, 0), 0, "no list: nothing found");
    let copy = Harness::new(&[], &[], &[], |_, _| {
        new_object::only_with_rcx(put as *const () as usize)
    });
    let mut target = 0usize;
    let at = std::ptr::from_mut(&mut target) as usize;
    assert_eq!(copy.call(at, 7, 0, 0), 1, "a target is copied to");
    assert_eq!(unsafe { std::ptr::read_volatile(&target) }, 7);
    assert_eq!(copy.call(0, 7, 0, 0), 0, "no target: no copy");
}
