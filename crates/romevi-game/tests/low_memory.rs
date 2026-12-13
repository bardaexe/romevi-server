//! The low 4 GiB reserved, in a process of its own (as the game's is when the framework
//! starts): what a script's 32-bit number can point at afterwards.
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

#[test]
fn after_the_reservation_no_script_number_is_a_usable_address() {
    let reservation = memory::reserve_low();
    println!("{reservation}");
    for region in &reservation.in_use {
        println!("  in use: {:#x} + {:#x}", region.base, region.size);
    }
    assert!(reservation.supported);
    assert!(reservation.regions > 0);
    // Most of the 4 GiB was free in a test process: well over half of it is now reserved.
    assert!(reservation.bytes > LOW / 2, "{reservation}");

    // Memory made afterwards lands above 4 GiB.
    let block = vec![1u8; 64 << 20];
    assert!(block.as_ptr() as u64 >= LOW, "{:p}", block.as_ptr());
    let arena = memory::Arena::new(128 * 1024).unwrap();
    assert!(arena.base().as_ptr() as u64 >= LOW);

    // Every number below 4 GiB is now either ours (no-access) or refused: numbers a MiB apart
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
    assert!(faulted > 2048);
    // The shared user data page is always mapped at 0x7FFE0000.
    assert!(memory::check(0x7FFE_0000).is_err());

    // Done again, there is nothing left to reserve.
    let again = memory::reserve_low();
    assert!(again.bytes < 0x10_0000, "{again}");
}
