// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Written by the ROME VI contributors, 2026, for the guards of `missing_parts.rs`.

//! The stubs of `missing_parts`, run on this machine (x86-64, Windows or Linux): each is put on
//! memory of its own with stand-ins for where it goes on (the way back after the replaced
//! bytes, the function's way out), then called with the registers the game has at its site.
//! A stand-in for a way notes which way was taken and the flags it was reached with, and
//! returns to the test; so a stub that leaves the stack other than it found it fails the test.

use std::arch::asm;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{entity_parts, handles, ped_parts, streams};
use super::{timed_values, timed_values::COLOUR_BYTES, timed_values::VALUE_BYTES};

/// The test's memory, and where in it are the ways, a third way, the stub and a stand-in
/// function.
const MEMORY: usize = 0x1000;
const BACK: usize = 0;
const EXIT: usize = 0x40;
const OTHER: usize = 0x80;
const STUB: usize = 0x100;
const FUNCTION: usize = 0x400;

/// What a way's stand-in leaves in `r11`.
const WENT_BACK: u64 = 1;
const WENT_OUT: u64 = 2;
const WENT_OTHER: u64 = 3;
/// The zero and carry flags, as bits of the flags register.
const ZERO_FLAG: u64 = 1 << 6;
const CARRY_FLAG: u64 = 1;

/// A way's stand-in: `pushfq; pop r10; mov r11d,way; ret`.
fn way(went: u64) -> Vec<u8> {
    let mut code = vec![0x9C, 0x41, 0x5A, 0x41, 0xBB];
    code.extend_from_slice(&(went as u32).to_le_bytes());
    code.push(0xC3);
    code
}

/// Executable memory of the test's own.
struct Code(*mut u8);

impl Code {
    /// The stand-ins for the three ways, and the stub `make` builds for their addresses.
    fn new(make: impl FnOnce(usize, usize, usize) -> Vec<u8>) -> Self {
        let code = Self(os::executable(MEMORY));
        code.put(BACK, &way(WENT_BACK));
        code.put(EXIT, &way(WENT_OUT));
        code.put(OTHER, &way(WENT_OTHER));
        let stub = make(code.at(BACK), code.at(EXIT), code.at(OTHER));
        code.put(STUB, &stub);
        code
    }

    fn at(&self, offset: usize) -> usize {
        self.0 as usize + offset
    }

    fn put(&self, offset: usize, bytes: &[u8]) {
        assert!(offset + bytes.len() <= MEMORY);
        // SAFETY: inside the test's own memory, which nothing runs while it is written.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.0.add(offset), bytes.len()) };
    }

    /// The stub called with `registers`.
    fn run(&self, registers: Registers) -> Registers {
        // SAFETY: the stub and its stand-ins, written above for exactly these registers.
        unsafe { call(self.at(STUB), registers) }
    }
}

impl Drop for Code {
    fn drop(&mut self) {
        // SAFETY: the test's own memory; nothing runs in it once the test is done.
        unsafe { os::free(self.0, MEMORY) };
    }
}

/// The registers a stub reads and leaves; `r10` comes back with the flags a way was reached
/// with, `r11` with the way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Registers {
    rax: u64,
    rcx: u64,
    rdx: u64,
    rsi: u64,
    rdi: u64,
    r8: u64,
    r10: u64,
    r11: u64,
    r14: u64,
}

/// Calls the code at `at` with `registers`, and gives them back as it left them.
///
/// # Safety
/// The code at `at` returns, leaves the stack as it found it and the registers other than these
/// as the calling conventions allow.
unsafe fn call(at: usize, mut registers: Registers) -> Registers {
    // SAFETY: the caller's promise.
    unsafe {
        asm!(
            "call r12",
            in("r12") at,
            inout("rax") registers.rax,
            inout("rcx") registers.rcx,
            inout("rdx") registers.rdx,
            inout("rsi") registers.rsi,
            inout("rdi") registers.rdi,
            inout("r8") registers.r8,
            inout("r10") registers.r10,
            inout("r11") registers.r11,
            inout("r14") registers.r14,
            clobber_abi("sysv64", "win64"),
        );
    }
    registers
}

/// The address of `value`, as a register holds it.
fn address<T>(value: &T) -> u64 {
    std::hint::black_box(value as *const T) as u64
}

/// The count in `counter`.
fn counted(counter: &AtomicU64) -> u64 {
    counter.load(Ordering::SeqCst)
}

#[test]
fn an_entity_without_its_object_goes_past_the_call() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| entity_parts::update(back, exit, counter));
    let mut entity = [0u64; 0x208 / 8];
    entity[1] = 0x1_0000_0003;
    let run = |entity: &[u64]| {
        code.run(Registers {
            rax: 0x55,
            rsi: address(&entity[0]),
            ..Registers::default()
        })
    };
    let updated = run(&entity);
    assert_eq!((updated.r11, updated.rax), (WENT_BACK, 0x55));
    assert_ne!(
        updated.r10 & ZERO_FLAG,
        0,
        "bit 2 clear: the jne goes on to the call"
    );
    entity[0x200 / 8] = 2 << 32;
    assert_eq!(
        run(&entity).r10 & ZERO_FLAG,
        0,
        "bit 2 set: the game's own way past"
    );
    assert_eq!(counted(&COUNT), 0);
    for tags_only in [0, 0xF] {
        entity[1] = tags_only;
        let past = run(&entity);
        assert_eq!((past.r11, past.rax), (WENT_OUT, 0x55));
    }
    assert_eq!(counted(&COUNT), 2);
}

#[test]
fn a_wheel_of_a_car_without_an_instance_finds_nothing() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| entity_parts::wheel(back, exit, counter));
    let mut instance = [0u16; 0xB18 / 2];
    let run = |rcx| {
        code.run(Registers {
            rcx,
            ..Registers::default()
        })
    };
    let other = run(address(&instance[0]));
    assert_eq!((other.r11, other.r10 & ZERO_FLAG), (WENT_BACK, 0));
    instance[0xB14 / 2] = 0x10;
    let equal = run(address(&instance[0]));
    assert_eq!(equal.r11, WENT_BACK);
    assert_ne!(equal.r10 & ZERO_FLAG, 0);
    assert_eq!(counted(&COUNT), 0);
    assert_eq!(run(0).r11, WENT_OUT);
    assert_eq!(counted(&COUNT), 1);
}

#[test]
fn a_siren_setter_for_a_car_without_its_part_does_nothing() {
    for (name, offset) in [("first", 0), ("twin", 1)] {
        static COUNTS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
        let counter = COUNTS[offset].as_ptr() as usize;
        let code = Code::new(|back, exit, _| entity_parts::siren(back, exit, counter));
        // The way back takes the five pushes off again, as the function's end would.
        let pops = [0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5E];
        code.put(BACK, &[&pops[..], &way(WENT_BACK)].concat());
        let present = code.run(Registers {
            rcx: 0x7000,
            rsi: 0x11,
            rdi: 0x22,
            r14: 0x33,
            ..Registers::default()
        });
        assert_eq!(present.r11, WENT_BACK, "{name}");
        assert_eq!((present.rsi, present.rdi, present.r14), (0x11, 0x22, 0x33));
        assert_eq!(counted(&COUNTS[offset]), 0);
        // Nothing is pushed yet on the way out: it is the function's bare `ret`.
        assert_eq!(code.run(Registers::default()).r11, WENT_OUT, "{name}");
        assert_eq!(counted(&COUNTS[offset]), 1);
    }
}

#[test]
fn an_entity_without_the_part_is_fastened_without_the_mark() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| entity_parts::mark(back, exit, counter));
    let part = [const { AtomicU64::new(0) }; 0x68 / 8];
    let run = |rcx, rdx| {
        code.run(Registers {
            rcx,
            rdx,
            ..Registers::default()
        })
    };
    let set = run(address(&part[0]), 1);
    assert_eq!((set.r11, set.r10 & ZERO_FLAG), (WENT_BACK, 0));
    assert_eq!(part[0x60 / 8].load(Ordering::SeqCst), 1, "the mark");
    assert_ne!(run(address(&part[0]), 0).r10 & ZERO_FLAG, 0, "dl clear");
    assert_eq!(counted(&COUNT), 0);
    for dl in [0, 1] {
        assert_eq!(run(0, dl).r11, WENT_OUT);
    }
    assert_eq!(counted(&COUNT), 2);
}

#[test]
fn a_new_entity_whose_model_has_no_bone_data_has_no_bone() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| entity_parts::bone(back, exit, counter));
    let run = |number: u16| {
        let bone = [0, 0, number, 0];
        let data = [address(&bone[0])];
        let found = code.run(Registers {
            rax: address(&data[0]),
            ..Registers::default()
        });
        (found, address(&bone[0]))
    };
    let (found, bone) = run(31);
    assert_eq!((found.r11, found.rdx, found.rax), (WENT_BACK, 31, bone));
    assert_eq!(
        run(u16::MAX).0.rdx,
        0xFFFF_FFFF,
        "-1 goes the game's own way after it"
    );
    assert_eq!(counted(&COUNT), 0);
    let empty = [0u64];
    let none = code.run(Registers {
        rax: address(&empty[0]),
        rdx: 7,
        ..Registers::default()
    });
    assert_eq!((none.r11, none.rdx, none.rax), (WENT_OUT, 0xFFFF_FFFF, 0));
    assert_eq!(counted(&COUNT), 1);
}

#[test]
fn a_person_without_the_part_is_not_writhing() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| ped_parts::writhe(back, exit, counter));
    let mut part = [0u8; 0xE60];
    part[0xE5D] = 0x40;
    let at = address(&part[0]);
    let read = code.run(Registers {
        rax: at,
        ..Registers::default()
    });
    assert_eq!((read.r11, read.rax), (WENT_BACK, (at & !0xFF) | 0x40));
    assert_eq!(code.run(Registers::default()).r11, WENT_OUT);
    assert_eq!(counted(&COUNT), 1);
}

#[test]
fn a_search_without_a_task_tree_finds_nothing() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| ped_parts::tree(back, exit, counter));
    let mut tree = [0u32; 6];
    tree[4] = 5;
    let run = |rcx| {
        code.run(Registers {
            rcx,
            ..Registers::default()
        })
    };
    let some = run(address(&tree[0]));
    assert_eq!((some.r11, some.r8, some.r10 & ZERO_FLAG), (WENT_BACK, 5, 0));
    tree[4] = u32::MAX;
    assert_ne!(run(address(&tree[0])).r10 & ZERO_FLAG, 0, "an empty tree");
    assert_eq!(counted(&COUNT), 0);
    assert_eq!(run(0).r11, WENT_OUT);
    assert_eq!(counted(&COUNT), 1);
}

#[test]
fn a_scenario_part_without_a_task_tree_has_no_point_type() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| ped_parts::scenario(back, exit, counter));
    let mut part = [0u64; 0x658 / 8];
    part[0x650 / 8] = 0x1234_5678;
    let run = |part: &[u64]| {
        code.run(Registers {
            rax: address(&part[0]),
            ..Registers::default()
        })
    };
    let tree = run(&part);
    assert_eq!((tree.r11, tree.rax), (WENT_BACK, 0x1234_5678));
    part[0x650 / 8] = 0;
    assert_eq!(run(&part).r11, WENT_OUT);
    assert_eq!(counted(&COUNT), 1);
}

#[test]
fn a_handle_list_that_shrank_ends_the_sweep() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| handles::sweep(back, exit, counter));
    let mut node = [0u64; 0x158 / 8];
    node[0x150 / 8] = 0xABCD_EF01;
    // Reached with the carry flag set: the stub keeps it for the code after the site.
    let entry = [&[0xF9][..], &super::code::jump(code.at(STUB))].concat();
    code.put(FUNCTION, &entry);
    let run = |count, left| {
        // SAFETY: the stand-in entry and the stub, written above.
        unsafe {
            call(
                code.at(FUNCTION),
                Registers {
                    rax: count,
                    rcx: address(&node[0]),
                    r14: left,
                    ..Registers::default()
                },
            )
        }
    };
    let moved = run(3, 2);
    assert_eq!(
        (moved.r11, moved.rdx, moved.rax),
        (WENT_BACK, 0xABCD_EF01, 6)
    );
    assert_ne!(moved.r10 & CARRY_FLAG, 0, "the flags as they came");
    assert_eq!(run(2, 2).r11, WENT_BACK);
    assert_eq!(counted(&COUNT), 0);
    for (count, left) in [(0, 1), (2, 5)] {
        let ended = run(count, left);
        assert_eq!((ended.r11, ended.rax), (WENT_OUT, count));
    }
    assert_eq!(counted(&COUNT), 2);
}

#[test]
fn a_timed_value_or_colour_without_variants_takes_the_unknown_entrys_way() {
    static COUNTS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
    for (index, replaced) in [VALUE_BYTES.as_slice(), COLOUR_BYTES.as_slice()]
        .iter()
        .enumerate()
    {
        let counter = COUNTS[index].as_ptr() as usize;
        let code = Code::new(|back, exit, other| {
            timed_values::timed(replaced, back, other, exit, counter)
        });
        let item = [0u64, 0, 0, 0x1000];
        let none = [0u64; 4];
        // The value adds to `rsi`, the colour to `rdi`.
        let run = |item: &[u64], flags: u64| {
            let found = code.run(Registers {
                rax: flags,
                rdx: address(&item[0]),
                rsi: 0x20,
                rdi: 0x20,
                ..Registers::default()
            });
            (
                found.r11,
                if index == 0 { found.rsi } else { found.rdi },
                found.r8,
            )
        };
        assert_eq!(run(&item, 1), (WENT_BACK, 0x1020, 0), "timed");
        assert_eq!(run(&item, 3), (WENT_OTHER, 0x1020, 0), "not timed");
        assert_eq!(counted(&COUNTS[index]), 0);
        assert_eq!(run(&none, 1), (WENT_OUT, 0x20, 0));
        assert_eq!(run(&none, 3), (WENT_OUT, 0x20, 0));
        assert_eq!(counted(&COUNTS[index]), 2);
    }
}

#[test]
fn a_dead_old_head_is_taken_as_an_empty_one() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|_, exit, _| streams::dead_head(exit, counter));
    let empty = code.run(Registers {
        rax: 12,
        ..Registers::default()
    });
    assert_eq!((empty.r11, empty.rax), (WENT_OUT, 12));
    assert_ne!(
        empty.r10 & ZERO_FLAG,
        0,
        "as the empty test leaves the flags"
    );
    assert_eq!(counted(&COUNT), 1);
}

#[test]
fn the_dead_heads_way_has_the_empty_head_in_r10() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|_, exit, _| streams::dead_head(exit, counter));
    // `mov rax,r10; ret` in place of the way out: what r10 holds there.
    code.put(EXIT, &[0x4C, 0x89, 0xD0, 0xC3]);
    let empty = code.run(Registers {
        rax: 12,
        ..Registers::default()
    });
    assert_eq!(empty.rax, u64::from(streams::EMPTY_HANDLE));
}

/// Puts a guard in by a near jump over a function of the test's own, runs it, and finds it in
/// on a second try. Only on Windows, where guards are written.
#[cfg(windows)]
#[test]
fn a_near_jump_goes_in_once_and_runs_its_stub() {
    use super::near_jumps;
    use super::patch::tests::read_own;
    use super::place::{ANOTHER_HOOK, Outcome};
    let code = Code::new(|_, _, _| Vec::new());
    // `mov eax,1; nop; nop`, then `ret`: the seven bytes are the site.
    let function = [0xB8, 1, 0, 0, 0, 0x90, 0x90, 0xC3];
    code.put(FUNCTION, &function);
    let at = code.at(FUNCTION);
    let back = at + function.len() - 1;
    // `mov eax,7`, then on after the site.
    let stub = [&[0xB8, 7, 0, 0, 0][..], &super::code::jump(back)].concat();
    let site = near_jumps::site("test", at, &function[..7], stub);
    // SAFETY: the function above, with the guard's stub once it is in.
    let run = || unsafe { call(at, Registers::default()) }.rax;
    assert_eq!(run(), 1);
    assert_eq!(near_jumps::install(&read_own, at, &site), Outcome::In);
    assert_eq!(run(), 7);
    assert_eq!(
        near_jumps::install(&read_own, at, &site),
        Outcome::AlreadyIn
    );
    let mut other = near_jumps::site("other", at, &function[..7], vec![0xC3]);
    other.stub.push(0xC3);
    assert_eq!(
        near_jumps::install(&read_own, at, &other),
        Outcome::Skipped(ANOTHER_HOOK)
    );
}

#[cfg(target_os = "linux")]
mod os {
    unsafe extern "C" {
        fn mmap(
            at: *mut u8,
            size: usize,
            protect: i32,
            flags: i32,
            file: i32,
            offset: i64,
        ) -> *mut u8;
        fn munmap(at: *mut u8, size: usize) -> i32;
    }

    /// `PROT_READ | PROT_WRITE | PROT_EXEC`, `MAP_PRIVATE | MAP_ANONYMOUS`, and what `mmap` gives
    /// when it fails.
    const READ_WRITE_EXECUTE: i32 = 7;
    const PRIVATE_ANONYMOUS: i32 = 0x22;
    const FAILED: isize = -1;

    pub(super) fn executable(size: usize) -> *mut u8 {
        // SAFETY: asks for new memory of our own.
        let at = unsafe {
            mmap(
                std::ptr::null_mut(),
                size,
                READ_WRITE_EXECUTE,
                PRIVATE_ANONYMOUS,
                -1,
                0,
            )
        };
        assert!(!at.is_null() && at as isize != FAILED);
        at
    }

    /// # Safety
    /// `at` came from [`executable`] with `size`, and nothing runs in it any more.
    pub(super) unsafe fn free(at: *mut u8, size: usize) {
        // SAFETY: the caller's promise.
        unsafe { munmap(at, size) };
    }
}

#[cfg(windows)]
mod os {
    use super::super::kernel::{self, EXECUTE_READWRITE};

    pub(super) fn executable(size: usize) -> *mut u8 {
        let at = kernel::allocate(size, EXECUTE_READWRITE);
        assert!(!at.is_null());
        at
    }

    /// # Safety
    /// `at` came from [`executable`], and nothing runs in it any more.
    pub(super) unsafe fn free(at: *mut u8, _size: usize) {
        // SAFETY: the caller's promise.
        unsafe { kernel::free(at) };
    }
}
