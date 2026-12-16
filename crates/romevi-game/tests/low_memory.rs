// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a script's 32-bit number can point at, in a process of its own: each one is refused
//! when it points into memory in use, and faults when it is used otherwise.
#![cfg(all(windows, target_arch = "x86_64"))]

use std::ffi::c_void;

use romevi_game::guard;
use romevi_game::memory::{self, LOW};

unsafe extern "C" fn writes(argument: *mut c_void) {
    // SAFETY: the test passes an address nothing may touch: the fault is the point.
    unsafe { argument.cast::<u64>().write_volatile(7) };
}

unsafe extern "C" fn reads(argument: *mut c_void) {
    // SAFETY: as above.
    let value = unsafe { argument.cast::<u64>().read_volatile() };
    std::hint::black_box(value);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn VirtualAlloc(address: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
    fn VirtualFree(address: *mut c_void, size: usize, kind: u32) -> i32;
}

#[test]
fn no_script_number_is_a_usable_address() {
    // Memory the game commits below 4 GiB after the framework started is refused too: the
    // low 4 GiB are not held empty (the game allocates there).
    const MEM_COMMIT_RESERVE: u32 = 0x3000;
    const PAGE_READWRITE: u32 = 0x04;
    const MEM_RELEASE: u32 = 0x8000;
    let low = (0x2000_0000..0xF000_0000u64)
        .step_by(0x100_0000)
        // SAFETY: a new mapping at a free fixed address, or a null if it is not free.
        .map(|at| unsafe {
            VirtualAlloc(
                at as *mut c_void,
                0x1_0000,
                MEM_COMMIT_RESERVE,
                PAGE_READWRITE,
            )
        })
        .find(|block| !block.is_null())
        .expect("some low address is free in a test process");
    let number = low as u64 as u32 | 0x128;
    assert_eq!(
        memory::check(number).unwrap_err().address,
        u64::from(number)
    );

    // Every number below 4 GiB is either refused or faults when used: numbers a MiB apart
    // through the whole range.
    let mut refused = 0u64;
    let mut faulted = 0u64;
    for page in (0..LOW).step_by(0x10_0000) {
        let number = page as u32 | 0x128;
        match memory::check(number) {
            Err(in_use) => {
                assert_eq!(in_use.address, u64::from(number));
                refused += 1;
            }
            Ok(()) => {
                // Accepted: reading or writing there faults, and the guard catches it.
                for touch in [writes, reads] {
                    // SAFETY: the fault is the point.
                    let fault = unsafe { guard::call(touch, number as usize as *mut c_void) }
                        .expect_err("an accepted number is no usable address");
                    assert_eq!(fault.code, 0xC000_0005);
                }
                faulted += 1;
            }
        }
    }
    println!("of 4,096 numbers a MiB apart: {faulted} fault when used, {refused} are refused");
    assert!(refused >= 1);
    // The shared user data page is always mapped at 0x7FFE0000.
    assert!(memory::check(0x7FFE_0000).is_err());
    // SAFETY: the block made above, released whole.
    unsafe { VirtualFree(low, 0, MEM_RELEASE) };
}
