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
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use super::streams;
use super::{entity_parts, handles, job_waits, loading, part_layers, ped_parts, prop_holder};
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
fn a_car_without_bone_matrices_takes_the_way_out() {
    /// A bone's offset in the matrices (`r14`), and where the mark is cleared after it.
    const BONE_OFFSET: u64 = 0x40;
    const MARK: usize = 0x3C;
    /// What the matrices hold before the mark is cleared.
    const SET: u32 = u32::MAX;
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| entity_parts::bones(back, exit, counter));
    let mark = (BONE_OFFSET as usize + MARK) / size_of::<u32>();
    // Written by the stub: its address taken from a mutable borrow.
    let mut matrices = [SET; 0x100 / 4];
    let matrices_at = std::hint::black_box(matrices.as_mut_ptr()) as u64;
    let mut part = [0u64; 0x80 / 8];
    part[0x78 / 8] = matrices_at;
    let run = |part: &[u64]| {
        code.run(Registers {
            rcx: address(&part[0]),
            r14: BONE_OFFSET,
            ..Registers::default()
        })
    };
    let placed = run(&part);
    assert_eq!((placed.r11, placed.rcx), (WENT_BACK, matrices_at));
    let cleared = std::hint::black_box(&matrices);
    assert_eq!(cleared[mark - 1..=mark + 1], [SET, 0, SET]);
    assert_eq!(counted(&COUNT), 0);
    let none = [0u64; 0x80 / 8];
    let left = run(&none);
    assert_eq!((left.r11, left.rcx), (WENT_OUT, address(&none[0])));
    assert_eq!(
        std::hint::black_box(&none),
        &[0; 0x80 / 8],
        "nothing written"
    );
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

/// How many times the stand-in for `Sleep` was called, with what, and whether its stack was
/// aligned for a call each time.
static SLEEPS: AtomicUsize = AtomicUsize::new(0);
static SLEPT_MILLISECONDS: AtomicUsize = AtomicUsize::new(0);
static MISALIGNED: AtomicUsize = AtomicUsize::new(0);
/// The slot the stand-in gives back on its third call, as another thread would.
static FREED_SLOT: AtomicUsize = AtomicUsize::new(0);
/// The sleeps after which a slot comes free.
const SLEEPS_TO_FREE: usize = 3;

extern "win64" fn sleep(milliseconds: u32) {
    let stack: usize;
    // SAFETY: reads the stack pointer only.
    unsafe { asm!("mov {}, rsp", out(reg) stack, options(nomem)) };
    if !stack.is_multiple_of(16) {
        MISALIGNED.fetch_add(1, Ordering::SeqCst);
    }
    SLEPT_MILLISECONDS.fetch_add(milliseconds as usize, Ordering::SeqCst);
    if SLEEPS.fetch_add(1, Ordering::SeqCst) + 1 == SLEEPS_TO_FREE {
        let slot = FREED_SLOT.load(Ordering::SeqCst) as *const AtomicU64;
        // SAFETY: a slot of the test's pool, alive while the search runs.
        unsafe { (*slot).store(0, Ordering::SeqCst) };
    }
    // A real `Sleep` may change every volatile register.
    // SAFETY: changes only registers the calling convention lets a callee change.
    unsafe {
        asm!(
            "pxor xmm0,xmm0", "pxor xmm5,xmm5", "xor r11d,r11d", "xor edx,edx", "xor r8d,r8d",
            "xor r9d,r9d", "xor r10d,r10d", "xor eax,eax",
            out("xmm0") _, out("xmm5") _, out("r11") _, out("rdx") _, out("r8") _, out("r9") _,
            out("r10") _, out("rax") _, options(nostack)
        );
    }
}

/// A search for a free slot like the game's (the pool in `rcx`: the number of slots at `+4`,
/// the slots at `+8`, 8 bytes each), with its stop over by the guard's near jump to `stub`.
fn search(at: usize, stub: usize) -> Vec<u8> {
    let mut code = vec![
        0x83, 0x79, 0x04, 0x00, // cmp dword [rcx+4],0
        0x7E, 0x20, // jle stop
        0x48, 0x8B, 0x51, 0x08, // mov rdx,[rcx+8]
        0x45, 0x31, 0xC0, // xor r8d,r8d
        0x31, 0xC0, // next: xor eax,eax
        0x41, 0xB9, 0x01, 0x00, 0x00, 0x00, // mov r9d,1
        0xF0, 0x46, 0x0F, 0xB1, 0x0C, 0xC2, // lock cmpxchg [rdx+r8*8],r9d
        0x74, 0x0E, // je found
        0x49, 0xFF, 0xC0, // inc r8
        0x44, 0x3B, 0x41, 0x04, // cmp r8d,[rcx+4]
        0x7C, 0xE7, // jl next
    ];
    let stop = at + code.len();
    code.extend_from_slice(
        &super::near_jumps::over(stop, job_waits::FULL_BYTES.len(), stub).unwrap(),
    );
    code.extend_from_slice(&[0x4A, 0x8D, 0x04, 0xC2, 0xC3]); // found: lea rax,[rdx+r8*8]; ret
    code
}

#[test]
fn a_full_pool_is_waited_for_and_the_slot_that_comes_free_is_taken() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let sleeping = sleep as *const () as usize;
    let code = Code::new(|_, _, _| Vec::new());
    let stub = job_waits::wait(code.at(FUNCTION), sleeping, counter);
    code.put(STUB, &stub);
    code.put(FUNCTION, &search(code.at(FUNCTION), code.at(STUB)));
    let slots: [AtomicU64; 4] = std::array::from_fn(|_| AtomicU64::new(1));
    FREED_SLOT.store(address(&slots[2]) as usize, Ordering::SeqCst);
    let pool = [4u64 << 32, address(&slots[0])];
    let kept = 0x5EED_u64;
    let xmm_kept: u64;
    let mut registers = Registers {
        rcx: address(&pool[0]),
        r11: kept,
        ..Registers::default()
    };
    // SAFETY: the search and the stub written above; `Sleep` is the stand-in.
    unsafe {
        asm!(
            "movq xmm0, r13",
            "call r12",
            "movq r13, xmm0",
            in("r12") code.at(FUNCTION),
            inlateout("r13") kept => xmm_kept,
            inout("rax") registers.rax,
            inout("rcx") registers.rcx,
            inout("r11") registers.r11,
            clobber_abi("sysv64", "win64"),
        );
    }
    assert_eq!(registers.rax, address(&slots[2]), "the slot that came free");
    assert_eq!(registers.rcx, address(&pool[0]), "the pool kept");
    assert_eq!(
        (registers.r11, xmm_kept),
        (kept, kept),
        "kept across the sleeps"
    );
    assert_eq!(SLEEPS.load(Ordering::SeqCst), SLEEPS_TO_FREE);
    assert_eq!(SLEPT_MILLISECONDS.load(Ordering::SeqCst), SLEEPS_TO_FREE);
    assert_eq!(
        MISALIGNED.load(Ordering::SeqCst),
        0,
        "the stack aligned for each call"
    );
    assert_eq!(counted(&COUNT), SLEEPS_TO_FREE as u64);
    assert!(slots.iter().all(|slot| slot.load(Ordering::SeqCst) == 1));
}

#[test]
fn a_pool_without_slots_still_stops_the_game() {
    let stub = job_waits::wait(0x1000, 0x2000, 0x3000);
    // `cmp dword [rcx+4],0; jle` (near): it goes to the stub's own `int3`.
    let relative = i32::from_le_bytes(stub[6..10].try_into().unwrap());
    let stop = (10 + relative) as usize;
    assert_eq!(stub[4..6], [0x0F, 0x8E]);
    assert_eq!((stub[stop], stop + 1), (0xCC, stub.len()));
}

#[test]
fn the_loading_screen_is_drawn_once_the_buffer_has_an_address() {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    static BUFFER: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let buffer = BUFFER.as_ptr() as usize;
    let code = Code::new(|back, exit, _| loading::step_with(buffer, back, exit, counter));
    // `mov r11b,way; ret`: the step's way, and the way past it, the step's length further on.
    code.put(BACK, &[0x41, 0xB3, WENT_BACK as u8, 0xC3]);
    code.put(
        BACK + loading::STEP_LEN,
        &[0x41, 0xB3, WENT_OTHER as u8, 0xC3],
    );
    let run = |rcx| {
        code.run(Registers {
            rax: 0x77,
            rcx,
            ..Registers::default()
        })
    };
    for rcx in [0x10, 0] {
        let skipped = run(rcx);
        assert_eq!((skipped.r11, skipped.rax), (WENT_OUT, 0x77));
    }
    assert_eq!(counted(&COUNT), 2);
    BUFFER.store(0x1_7190_0000, Ordering::SeqCst);
    assert_eq!(run(0x10).r11, WENT_BACK, "the step");
    assert_eq!(
        (run(0).r11, run(0).rax),
        (WENT_OTHER, 0x77),
        "the je over it"
    );
    assert_eq!(counted(&COUNT), 2);
}

/// Puts a guard in by a near jump over a function of the test's own, runs it, and finds it in
/// on a second try. Only on Windows, where guards are written.
#[test]
fn a_drawn_part_whose_layers_were_freed_has_nothing_to_draw() {
    /// A made-up image, where the lists' vtables are; the stub only compares with it.
    const IMAGE: std::ops::Range<usize> = 0x1_4000_0000..0x1_4B06_D000;
    /// What `rax` and the upper half of `rdi` hold before; `rax` is kept, `rdi` set.
    const KEPT: u64 = 0x55;
    const BEFORE: u64 = 0xFFFF_FFFF_0000_0099;
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, _| part_layers::layers(back, exit, IMAGE, counter));
    let vtable = (IMAGE.start + IMAGE.len() / 2) as u64;
    // A list: its object's vtable word, its room and how many it holds, two entries.
    let run = |vtable: u64, room: u32, held: u32, listed: bool| {
        let object = [vtable, u64::from(room) | u64::from(held) << 32, 7, 7];
        let list = if listed { address(&object[1]) } else { 0 };
        let mut part = [0u64; 0x78 / 8];
        part[0x70 / 8] = list;
        let left = code.run(Registers {
            rax: KEPT,
            rcx: address(&part[0]),
            rdi: BEFORE,
            ..Registers::default()
        });
        assert_eq!((left.rax, left.rsi), (KEPT, list));
        (left.r11, left.rdi)
    };
    for (room, held) in [(18, 3), (18, 0), (18, 18), (4, 4), (40, 30)] {
        assert_eq!(run(vtable, room, held, true), (WENT_BACK, u64::from(held)));
    }
    assert_eq!(counted(&COUNT), 0);
    let freed = [
        (0, 18, 3, true),
        (IMAGE.end as u64, 18, 3, true),
        (IMAGE.start as u64 - 8, 18, 3, true),
        (vtable, 18, 19, true),
        (vtable, 0, 1, true),
        (vtable, 18, 3, false),
    ];
    for (count, (vtable, room, held, listed)) in freed.into_iter().enumerate() {
        assert_eq!(run(vtable, room, held, listed), (WENT_OUT, 0), "{count}");
        assert_eq!(counted(&COUNT), count as u64 + 1);
    }
}

#[test]
fn a_prop_whose_holder_is_gone_is_not_let_go() {
    /// The sign flag, as a bit of the flags register: `test rax,rax` sets it from `rax`.
    const SIGN_FLAG: u64 = 1 << 7;
    /// A holder and a value of `rax` with its top bit set, which the stub keeps.
    const HOLDER: u64 = 0x2_0000_0010;
    const DATA: u64 = 0x8000_0000_0000_0040;
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let counter = COUNT.as_ptr() as usize;
    let code = Code::new(|back, exit, fault| prop_holder::holder(back, fault, exit, counter));
    let run = |rdi: u64, rax: u64| {
        let before = Registers {
            rax,
            rcx: 0x11,
            rdx: 0x22,
            rsi: 0x33,
            rdi,
            r8: 0x44,
            r14: 0x55,
            ..Registers::default()
        };
        let left = code.run(before);
        let kept = Registers {
            r10: before.r10,
            r11: before.r11,
            ..left
        };
        assert_eq!(kept, before, "every register kept");
        (left.r11, left.r10 & (ZERO_FLAG | SIGN_FLAG | CARRY_FLAG))
    };
    assert_eq!(run(HOLDER, DATA), (WENT_BACK, SIGN_FLAG), "as test rax,rax");
    assert_eq!(
        run(HOLDER, 0),
        (WENT_OTHER, ZERO_FLAG),
        "on to the fault's read"
    );
    assert_eq!(counted(&COUNT), 0);
    for (count, rax) in [DATA, 0].into_iter().enumerate() {
        assert_eq!(run(0, rax).0, WENT_OUT, "{rax}");
        assert_eq!(counted(&COUNT), count as u64 + 1);
    }
}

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
