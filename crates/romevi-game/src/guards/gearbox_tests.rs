// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the gearbox guards (`gearbox.rs`).

//! The gearbox guards' stubs, run as the whole workers they replace: with stand-ins for the
//! game's vehicle lookup, gearbox lookup and gear setter, given a vehicle with a gearbox, one
//! without, and no vehicle.

use std::sync::atomic::{AtomicU64, Ordering};

use super::gearbox::{count, set};
use super::kernel;

/// A vehicle: its handle at `+0x9C`.
#[repr(C, align(16))]
struct Vehicle([u32; 0x40]);
/// A gearbox: its gear count at `+0xE4`.
#[repr(C, align(16))]
struct Gearbox([u32; 0x40]);

const HANDLE_WORD: usize = 0x9C / 4;
const GEARS_WORD: usize = 0xE4 / 4;
/// The handle of the vehicle that has a gearbox.
const GEARED: u32 = 0x4_0001;
const GEARS: u32 = 6;

static GEARBOX: Gearbox = {
    let mut words = [0; 0x40];
    words[GEARS_WORD] = GEARS;
    Gearbox(words)
};

/// The vehicle lookup's stand-in: the value's low half is the vehicle's address (0: none).
extern "system" fn vehicle_of(value: *const [u64; 2]) -> u64 {
    // SAFETY: the worker passes the 16 bytes it copied to its frame.
    unsafe { (*value)[0] }
}

/// The gearbox lookup's stand-in: only [`GEARED`] has one.
extern "system" fn gearbox_of(handle: u32) -> u64 {
    if handle == GEARED {
        (&raw const GEARBOX) as u64
    } else {
        0
    }
}

/// The setter's stand-in: where it was given the gearbox, and the gears.
static SET: AtomicU64 = AtomicU64::new(0);
extern "system" fn gears_set(at: u64, highest: u32, lowest: u32) {
    let gearbox = (&raw const GEARBOX) as u64;
    let from_gearbox = at.wrapping_sub(gearbox);
    SET.store(
        from_gearbox << 32 | u64::from(highest) << 16 | u64::from(lowest),
        Ordering::SeqCst,
    );
}

/// `stub` in executable memory of its own, for the test's length.
struct Code(*mut u8);

impl Code {
    fn new(stub: &[u8]) -> Self {
        let at = kernel::allocate(stub.len(), kernel::EXECUTE_READWRITE);
        assert!(!at.is_null());
        // SAFETY: new memory of our own, as long as the stub.
        unsafe { std::ptr::copy_nonoverlapping(stub.as_ptr(), at, stub.len()) };
        kernel::flush(at, stub.len());
        Self(at)
    }
}

impl Drop for Code {
    fn drop(&mut self) {
        // SAFETY: the test's own memory; nothing runs in it any more.
        unsafe { kernel::free(self.0) };
    }
}

fn vehicle(handle: u32) -> Vehicle {
    let mut words = [0; 0x40];
    words[HANDLE_WORD] = handle;
    Vehicle(words)
}

#[test]
fn a_vehicle_without_a_gearbox_has_no_gears() {
    let code = Code::new(&count(
        vehicle_of as *const () as usize,
        gearbox_of as *const () as usize,
    ));
    // SAFETY: the stub is a whole worker: `fn(&[u64; 2]) -> u32`.
    let worker: extern "system" fn(*const [u64; 2]) -> u32 = unsafe { std::mem::transmute(code.0) };
    let geared = vehicle(GEARED);
    let boat = vehicle(0x4_0002);
    let value = |vehicle: &Vehicle| [(&raw const *vehicle) as u64, 0];
    assert_eq!(worker(&value(&geared)), GEARS);
    assert_eq!(worker(&value(&boat)), 0, "no gearbox: no gears");
    assert_eq!(worker(&[0, 0]), 0, "no vehicle");
}

#[test]
fn a_vehicle_without_a_gearbox_has_nothing_set() {
    let code = Code::new(&set(
        vehicle_of as *const () as usize,
        gearbox_of as *const () as usize,
        gears_set as *const () as usize,
    ));
    // SAFETY: the stub is a whole worker: `fn(&[u64; 2], highest, lowest)`.
    let worker: extern "system" fn(*const [u64; 2], u32, u32) =
        unsafe { std::mem::transmute(code.0) };
    let geared = vehicle(GEARED);
    let boat = vehicle(0x4_0002);
    let value = |vehicle: &Vehicle| [(&raw const *vehicle) as u64, 0];
    worker(&value(&geared), 5, 2);
    // The setter is given `gearbox + 0x10`.
    assert_eq!(SET.swap(0, Ordering::SeqCst), 0x10 << 32 | 5 << 16 | 2);
    worker(&value(&boat), 5, 2);
    worker(&[0, 0], 5, 2);
    assert_eq!(SET.load(Ordering::SeqCst), 0, "nothing set");
}
