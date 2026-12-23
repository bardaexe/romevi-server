// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7: the tests of
// `mods/sixm/src/native_guards.rs`. Changed by the ROME VI contributors, 2026: the contact
// lists' test no longer measures time, and the stubs are the split files' (`vehicle.rs`,
// `world.rs`, `update.rs`).

//! The guards' stubs, run: each is put behind a stand-in for the code before it (a wrapper with
//! the title's frame) and given stand-ins for where it goes on (the valid way and the failure
//! way), then called with present, missing and partial objects.

use super::code::{call, jump};
use super::kernel;
use super::update::*;
use super::vehicle::*;
use super::world::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static GATE_LOOKUPS: AtomicUsize = AtomicUsize::new(0);
static FIRST: AtomicUsize = AtomicUsize::new(0);
static SECOND: AtomicUsize = AtomicUsize::new(0);
extern "system" fn gate_lookup(handle: u32) -> usize {
    GATE_LOOKUPS.fetch_add(1, Ordering::SeqCst);
    usize::from(handle & 1 != 0)
}
extern "system" fn first_getter(handle: u32) -> usize {
    FIRST.store(handle as usize, Ordering::SeqCst);
    11
}
extern "system" fn second_getter(handle: u32) -> usize {
    SECOND.store(handle as usize, Ordering::SeqCst);
    22
}
static ENABLED: [u32; 11] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4];
static DISABLED: [u32; 11] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8];
static COLLISION_HANDLE: AtomicUsize = AtomicUsize::new(0);
static COLLISION_FLAGS: [[u32; 11]; 5] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8],
    [0; 11],
];
extern "system" fn collision_lookup(handle: u32) -> usize {
    COLLISION_HANDLE.store(handle as usize, Ordering::SeqCst);
    if handle == 0 {
        0
    } else {
        COLLISION_FLAGS[(handle - 1) as usize].as_ptr() as usize
    }
}
static MOTION_LOOKUPS: AtomicUsize = AtomicUsize::new(0);
extern "system" fn motion_lookup(handle: u32) -> usize {
    MOTION_LOOKUPS.fetch_add(1, Ordering::SeqCst);
    // A real call may overwrite every volatile argument register.
    unsafe {
        std::arch::asm!(
            "pxor xmm0,xmm0", "pxor xmm1,xmm1", "pxor xmm2,xmm2",
            "pxor xmm3,xmm3", "pxor xmm4,xmm4", "pxor xmm5,xmm5",
            "xor r8d,r8d", "xor r9d,r9d", "xor edx,edx",
            out("xmm0") _, out("xmm1") _, out("xmm2") _,
            out("xmm3") _, out("xmm4") _, out("xmm5") _,
            out("r8") _, out("r9") _, out("rdx") _, options(nostack)
        );
    }
    usize::from(handle & 1 != 0)
}
extern "system" fn later_lookup(handle: u32) -> usize {
    match handle {
        0 => 0,
        1 => DISABLED.as_ptr() as usize,
        _ => ENABLED.as_ptr() as usize,
    }
}

/// The harness's memory: the wrapper, the valid way, the failure way and the stub, 64 bytes
/// apart (the stub gets the rest).
const HARNESS: usize = 512;

struct Harness(*mut u8);
impl Drop for Harness {
    fn drop(&mut self) {
        // SAFETY: the harness's own memory; nothing runs in it once the test is done.
        unsafe { kernel::free(self.0) };
    }
}
impl Harness {
    fn new(
        wrapper: &[u8],
        valid: &[u8],
        fail: &[u8],
        make: impl FnOnce(usize, usize) -> Vec<u8>,
    ) -> Self {
        unsafe {
            let p = kernel::allocate(HARNESS, kernel::EXECUTE_READWRITE);
            assert!(!p.is_null());
            let h = Self(p);
            let stub = make(p.add(64) as usize, p.add(128) as usize);
            for (offset, bytes) in [
                (0, wrapper),
                (wrapper.len(), jump(p.add(192) as usize).as_slice()),
                (64, valid),
                (128, fail),
                (192, &stub),
            ] {
                assert!(offset + bytes.len() <= HARNESS);
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.add(offset), bytes.len());
            }
            kernel::flush(p, HARNESS);
            h
        }
    }
    unsafe fn call(&self, a: usize, b: usize) -> u64 {
        let f: extern "system" fn(usize, usize) -> u64 = unsafe { std::mem::transmute(self.0) };
        f(a, b)
    }
}

extern "system" fn link_place(me: *const usize, out: *mut [u32; 4]) {
    unsafe {
        out.write([me.add(1).read() as u32, 2, 3, 4]);
    }
}

static MODEL: [u8; 0xA2] = [0x20; 0xA2];
extern "system" fn model_info(id: u32) -> usize {
    if id == 0 { 0 } else { MODEL.as_ptr() as usize }
}
#[test]
fn a_person_without_model_info_takes_the_no_flags_way() {
    let wrapper = [0x53, 0x48, 0x83, 0xEC, 0x20]; // push rbx; sub rsp,20h
    let end = [0x48, 0x83, 0xC4, 0x20, 0x5B, 0xC3];
    // The flag tests: what the model info says; the no-flags way: the object + 1.
    let valid = [&[0x48, 0x0F, 0xB6, 0x40, 0x15][..], &end].concat(); // movzx rax,byte [rax+15h]
    let none = [&[0x48, 0x8D, 0x41, 0x01][..], &end].concat(); // lea rax,[rcx+1]
    let h = Harness::new(&wrapper, &valid, &none, |resume, none| {
        model_flags(resume, none, model_info as *const () as usize)
    });
    let mut object = [0u32; 0xA0 / 4];
    let flags = object[0x9C / 4..].as_mut_ptr();
    let with = object.as_ptr() as usize;
    // SAFETY: a word of the object, which the stub reads through its address.
    unsafe { flags.write_volatile(0xBAE) };
    assert_eq!(unsafe { h.call(with, 0) }, 0x20);
    // SAFETY: as above.
    unsafe { flags.write_volatile(0) };
    assert_eq!(unsafe { h.call(with, 0) }, with as u64 + 1);
}

#[test]
fn a_link_gone_midway_takes_the_updates_own_way_out() {
    // The real frame's scratch at +20h, with RSI and RDI kept.
    let wrapper = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x48, 0x48, 0x89, 0xCE];
    let end = [0x48, 0x83, 0xC4, 0x48, 0x5F, 0x5E, 0xC3];
    let valid = [&[0x48, 0x8B, 0x07][..], &end].concat(); // mov rax,[rdi]
    // and byte [rsi+804h],DFh as the title has it; xor eax,eax.
    let gone = [&LINK_GONE_BYTES[..7], &[0x31, 0xC0], &end].concat();
    let h = Harness::new(&wrapper, &valid, &gone, link);
    let mut table = [0usize; 0xB0 / 8 + 1];
    table[0xB0 / 8] = link_place as *const () as usize;
    let object = [table.as_ptr() as usize, 7];
    let mut update = [0usize; 0x810 / 8];
    update[0x780 / 8] = object.as_ptr() as usize;
    update[0x800 / 8] = 0x21 << 32;
    unsafe {
        assert_eq!(h.call(update.as_mut_ptr() as usize, 0), (2 << 32) | 7);
        assert_eq!(update.as_ptr().add(0x800 / 8).read_volatile(), 0x21 << 32);
        update.as_mut_ptr().add(0x780 / 8).write_volatile(0);
        assert_eq!(h.call(update.as_mut_ptr() as usize, 0), 0);
        assert_eq!(update.as_ptr().add(0x800 / 8).read_volatile(), 0x01 << 32);
    }
}

extern "system" fn registered(handle: u32) -> u8 {
    u8::from(handle != 7)
}

#[test]
fn an_object_already_gone_is_left_be_and_the_next_is_destroyed() {
    // What the title does on from its check, with its own frame's end:
    // mov eax,esi; add rsp,30h; pop rbx; pop rdi; pop rsi; ret.
    let on = [0x89, 0xF0, 0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0xC3];
    let stub = |resume, _| destroy(resume, registered as *const () as usize);
    let h = Harness::new(&[], &on, &[0xC3], stub);
    assert_eq!(
        unsafe { h.call(7, 0) } & 0xFF,
        0,
        "gone: the check's own no"
    );
    assert_eq!(unsafe { h.call(0xFB797, 0) }, 0xFB797);
    assert_eq!(unsafe { h.call(0xFB798, 0) }, 0xFB798);
}

#[test]
fn a_ground_check_without_its_list_finds_no_ground() {
    // rbx, rsi kept; rsi = the contacts; the second argument at +D8h,
    // where the title's frame has its flag.
    let wrapper = [
        0x53, 0x56, 0x48, 0x81, 0xEC, 0xE8, 0, 0, 0, // push rbx; push rsi; sub rsp,E8h
        0x48, 0x89, 0xCE, // mov rsi,rcx
        0x88, 0x94, 0x24, 0xD8, 0, 0, 0, // mov [rsp+D8h],dl
    ];
    let end = [0x48, 0x81, 0xC4, 0xE8, 0, 0, 0, 0x5E, 0x5B, 0xC3];
    // setne al; movzx eax,al; shl eax,16; or eax,ebx: the flag, the count.
    let on = [
        &[
            0x0F, 0x95, 0xC0, 0x0F, 0xB6, 0xC0, 0xC1, 0xE0, 0x10, 0x09, 0xD8,
        ][..],
        &end,
    ]
    .concat();
    // The title's own way out, then movzx eax,al.
    let none = [&GROUND_NONE_BYTES[..], &[0x0F, 0xB6, 0xC0], &end].concat();
    let h = Harness::new(&wrapper, &on, &none, ground);
    let list = [0u64; 8];
    let contacts = |list: usize, count: u64| [list, 0, 0, (count << 48) as usize];
    let call = |c: &[usize; 4], flag: usize| unsafe { h.call(c.as_ptr() as usize, flag) };
    let at = list.as_ptr() as usize;
    assert_eq!(call(&contacts(at, 3), 0), 3);
    assert_eq!(call(&contacts(at, 3), 1), (1 << 16) | 3);
    assert_eq!(call(&contacts(at, 0), 0), 0);
    assert_eq!(call(&contacts(0, 3), 0), 0, "a count and no list");
}

extern "system" fn nap(ms: u32) {
    std::thread::sleep(std::time::Duration::from_millis(u64::from(ms)));
}
extern "system" fn first_call(handle: u32) -> u64 {
    u64::from(handle)
}
static INSIDE: AtomicUsize = AtomicUsize::new(0);
static MOST_INSIDE: AtomicUsize = AtomicUsize::new(0);
static GIVEN_BACK: AtomicUsize = AtomicUsize::new(0);
/// What the title does from there: its list given back, if there is one.
extern "system" fn empty_contacts(list: *mut usize) {
    MOST_INSIDE.fetch_max(INSIDE.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
    unsafe {
        if list.read_volatile() != 0 {
            for _ in 0..200 {
                std::hint::spin_loop();
            }
            GIVEN_BACK.fetch_add(1, Ordering::SeqCst);
            list.write_volatile(0);
        }
    }
    INSIDE.fetch_sub(1, Ordering::SeqCst);
}

#[test]
fn contacts_are_given_back_once_by_whoever_is_first() {
    let locks: Vec<std::sync::atomic::AtomicU32> =
        (0..CONTACTS_LOCKS).map(|_| Default::default()).collect();
    // mov rcx,rsi; call; add rsp,20h; pop rsi; ret
    let on = [
        &[0x48, 0x89, 0xF1][..],
        &call(empty_contacts as *const () as usize),
        &[0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3],
    ]
    .concat();
    let h = Harness::new(&[], &on, &[0xC3], |resume, _| {
        contacts(
            resume,
            first_call as *const () as usize,
            locks.as_ptr() as usize,
            nap as *const () as usize,
        )
    });
    let at = h.0 as usize;
    let run = move |list: usize| {
        let f: extern "system" fn(usize) = unsafe { std::mem::transmute(at) };
        f(list)
    };
    let mut list = [1usize; 8];
    let p = list.as_mut_ptr() as usize;
    const ROUNDS: usize = 3000;
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                for _ in 0..ROUNDS {
                    if start.wait().is_leader() {
                        unsafe { (p as *mut usize).write_volatile(1) };
                    }
                    start.wait();
                    run(p);
                }
            });
        }
    });
    assert_eq!(
        (
            GIVEN_BACK.load(Ordering::SeqCst),
            MOST_INSIDE.load(Ordering::SeqCst)
        ),
        (ROUNDS, 1)
    );
    assert!(locks.iter().all(|l| l.load(Ordering::SeqCst) == 0));
    // Its holder faulted and never gave it back: taken over, then free.
    locks.iter().for_each(|l| l.store(1, Ordering::SeqCst));
    run(p);
    assert_eq!(
        locks
            .iter()
            .filter(|l| l.load(Ordering::SeqCst) == 0)
            .count(),
        1
    );
    // The lock taken over is given back: the next call takes it at once.
    run(p);
    assert_eq!(
        locks
            .iter()
            .filter(|l| l.load(Ordering::SeqCst) == 0)
            .count(),
        1
    );
}

#[test]
fn what_an_object_holds_is_taken_by_one() {
    // add rsp,20h; pop rbx; pop rdi; pop rsi; ret: what was taken.
    let h = Harness::new(
        &[],
        &[0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3],
        &[0xC3],
        |resume, _| held(resume),
    );
    let mut object = [5usize; 0xC0 / 8 + 2];
    let p = object.as_mut_ptr();
    unsafe {
        assert_eq!(h.call(p as usize, 0), 5);
        assert_eq!(h.call(p as usize, 0), 0);
        assert_eq!(
            (
                p.add(0xC0 / 8 - 1).read_volatile(),
                p.add(0xC0 / 8 + 1).read_volatile()
            ),
            (5, 5)
        );
    }
}

#[test]
fn a_missing_part_is_passed_over() {
    // push rbx; push r15; mov eax,edx; movzx r15d,dx; mov rbx,rcx
    let wrapper = [
        0x53, 0x41, 0x57, 0x89, 0xD0, 0x44, 0x0F, 0xB7, 0xFA, 0x48, 0x89, 0xCB,
    ];
    let on = [0x48, 0x8D, 0x04, 0x11, 0x41, 0x5F, 0x5B, 0xC3]; // lea rax,[rcx+rdx]
    let h = Harness::new(&wrapper, &on, &[0x31, 0xC0, 0x41, 0x5F, 0x5B, 0xC3], piece);
    let (wheel, door) = ([0u64, 0, 8], [0u64, 0, 7]);
    let parts = [wheel.as_ptr() as usize, door.as_ptr() as usize, 0];
    let p = parts.as_ptr() as usize;
    unsafe {
        assert_eq!(h.call(p, 0), p as u64);
        assert_eq!((h.call(p, 1), h.call(p, 2)), (0, 0));
    }
}

#[test]
fn no_list_is_an_empty_list() {
    // push rbp; push r15; mov rax,rcx
    let on = [0x4A, 0x8D, 0x44, 0x3D, 0, 0x41, 0x5F, 0x5D, 0xC3]; // lea rax,[rbp+r15]
    let h = Harness::new(
        &[0x55, 0x41, 0x57, 0x48, 0x89, 0xC8],
        &on,
        &[0x31, 0xC0, 0x41, 0x5F, 0x5D, 0xC3],
        list,
    );
    let (two, none) = ([2u64 << 32, 100], [0u64, 100]);
    unsafe {
        assert_eq!(h.call(two.as_ptr() as usize, 0), 102);
        assert_eq!((h.call(none.as_ptr() as usize, 0), h.call(0, 0)), (0, 0));
    }
}

#[test]
fn natives_on_what_is_not_there_answer_nothing() {
    let hand = [
        0x48, 0x8D, 0x04, 0x1E, 0x48, 0x83, 0xC4, 0x40, 0x5B, 0x5F, 0x5E, 0xC3,
    ]; // lea rax,[rsi+rbx]
    let h = Harness::new(&[], &hand, &[0xC3], |resume, _| {
        handbrake(resume, first_call as *const () as usize)
    });
    assert_eq!(unsafe { (h.call(0, 1), h.call(0x1000, 1)) }, (0, 0x1001));
    let controls = [0x4C, 0x01, 0xC0, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0xC3]; // add rax,r8
    let h = Harness::new(&[], &controls, &[0xC3], |resume, _| {
        nothing(&CONTROL_BYTES, resume)
    });
    let car = [0u64, 0, 0, 0, 0, 40];
    assert_eq!(
        unsafe { (h.call(0, 2 << 32), h.call(car.as_ptr() as usize, 2 << 32)) },
        (0, 42)
    );
    let blips = [
        0x48, 0x89, 0xF0, 0x48, 0x29, 0xF8, 0x48, 0x83, 0xC4, 0x28, 0x5B, 0x5D, 0x5F, 0x5E, 0xC3,
    ]; // rsi-rdi
    let h = Harness::new(&[], &blips, &[0xC3], |resume, _| {
        nothing(&BLIP_BYTES, resume)
    });
    assert_eq!(unsafe { (h.call(0, 0), h.call(0x1000, 0)) }, (0, 0x78));
}

static CONTACT_CALLS: AtomicUsize = AtomicUsize::new(0);
extern "system" fn sample_contact(
    out: *mut [u32; 4],
    surface: *const u32,
    handle: u64,
    point: *const [u32; 4],
    mask: u32,
) -> u64 {
    CONTACT_CALLS.fetch_add(1, Ordering::SeqCst);
    // A null surface reaching this function would recreate the crash.
    unsafe {
        out.write([surface.read(), handle as u32, (*point)[2], mask]);
    }
    0xABCD
}

#[test]
fn missing_contact_surface_uses_zero_fallback_before_locks_and_preserves_valid_samples() {
    // Model the real caller's aligned stack scratch at +C0h and its fifth
    // stack argument at +20h. Preserve RSI/XMM6 across the harness itself.
    let wrapper = [
        0x56, 0x48, 0x81, 0xEC, 0, 1, 0, 0, 0xC5, 0xF8, 0x29, 0xB4, 0x24, 0xE0, 0, 0, 0, 0x48,
        0x89, 0xCE, // rsi = destination
        0x48, 0x8D, 0x8C, 0x24, 0xC0, 0, 0, 0, // rcx = scratch
        0x8B, 0x84, 0x24, 0x30, 1, 0, 0, // fifth incoming argument
        0x89, 0x44, 0x24, 0x20, 0xC5, 0xC8, 0x57, 0xF6, // xmm6 = zero, as in the real loop
    ];
    let unwind = [
        0xC5, 0xF8, 0x28, 0xB4, 0x24, 0xE0, 0, 0, 0, 0x48, 0x81, 0xC4, 0, 1, 0, 0, 0x5E, 0xC3,
    ];
    let mut valid = vec![0xC5, 0xF8, 0x29, 0x06, 0xB8, 1, 0, 0, 0];
    valid.extend_from_slice(&unwind);
    let mut empty = vec![0xC5, 0xF8, 0x29, 0x36, 0xB8, 2, 0, 0, 0];
    empty.extend_from_slice(&unwind);
    let h = Harness::new(&wrapper, &valid, &empty, |resume, fail| {
        contact(resume, fail, sample_contact as *const () as usize)
    });
    let f: extern "system" fn(*mut [u32; 4], *const u32, u64, *const [u32; 4], u32) -> u64 =
        unsafe { std::mem::transmute(h.0) };
    #[repr(align(16))]
    struct Vector([u32; 4]);
    let mut out = Vector([0xDEAD; 4]);
    let point = Vector([11, 22, 33, 44]);
    let surface = 0x12345678;
    CONTACT_CALLS.store(0, Ordering::SeqCst);
    for present in [false, true, false, true] {
        out.0 = [0xDEAD; 4];
        let before = CONTACT_CALLS.load(Ordering::SeqCst);
        let result = f(
            &mut out.0,
            if present { &surface } else { std::ptr::null() },
            0x98765432,
            &point.0,
            0xAABBCCDD,
        );
        assert_eq!(result, if present { 1 } else { 2 });
        assert_eq!(
            out.0,
            if present {
                [surface, 0x98765432, 33, 0xAABBCCDD]
            } else {
                [0; 4]
            }
        );
        assert_eq!(
            CONTACT_CALLS.load(Ordering::SeqCst),
            before + usize::from(present)
        );
    }
}

#[test]
fn collision_target_checks_both_flag_bits_and_keeps_cleanup_and_call_arguments() {
    let wrapper = [0x53, 0x55, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCB];
    let end = [0x48, 0x83, 0xC4, 0x28, 0x5D, 0x5B, 0xC3];
    // Original continuation sets EDX=[target+E8h], ECX=EBP for F2A400.
    let mut valid = vec![
        0x8B, 0x93, 0xE8, 0, 0, 0, 0x89, 0xE9, 0x48, 0xC1, 0xE2, 32, 0x89, 0xC8, 0x48, 0x09, 0xD0,
    ];
    valid.extend_from_slice(&end);
    let mut cleanup = vec![0xFF, 0x83, 0xEC, 0, 0, 0, 0x31, 0xC0];
    cleanup.extend_from_slice(&end);
    let h = Harness::new(&wrapper, &valid, &cleanup, |resume, fail| {
        collision(resume, fail, collision_lookup as *const () as usize)
    });
    let mut target = [0u32; 64];
    target[0xE8 / 4] = 0xAABB;
    for handle in 0..6u32 {
        target[0x9C / 4] = handle;
        target[0xEC / 4] = 0;
        let result = unsafe { h.call(target.as_ptr() as usize, 0) };
        assert_eq!(COLLISION_HANDLE.load(Ordering::SeqCst), handle as usize);
        if handle < 4 {
            assert_eq!(result, 0);
            assert_eq!(target[0xEC / 4], 1); // cleanup, not a raw early RET
        } else {
            assert_eq!(result, (0xAABBu64 << 32) | u64::from(handle));
            assert_eq!(target[0xEC / 4], 0);
        }
    }
}

#[test]
fn part_set_rejects_incomplete_members_before_any_update_and_preserves_arguments() {
    // Resume after the actual 518D3C0 prologue, including a fifth argument
    // on the original stack. A rejected set must never enter this code.
    let valid = [
        0x48, 0x89, 0xC8, 0x4C, 0x01, 0xC0, 0x44, 0x8B, 0x92, 0x94, 0, 0, 0, 0x66, 0x0F, 0x7E,
        0xDA, 0x48, 0x01, 0xD0, 0x4C, 0x01, 0xD0, 0x48, 0x03, 0x84, 0x24, 0, 3, 0, 0, 0x48, 0x81,
        0xC4, 0x98, 2, 0, 0, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41,
        0x5F, 0xC3,
    ];
    let h = Harness::new(&[], &valid, &[0xC3], |resume, _| parts(resume));
    let f: extern "system" fn(u64, usize, u64, f32, u64) -> u64 =
        unsafe { std::mem::transmute(h.0) };
    let mut state = [0usize; 20];
    let mut first = [0usize; 0x11A0 / 8];
    let mut second = [0usize; 0x11A0 / 8];
    for part in [&mut first, &mut second] {
        part[0x1168 / 8] = 1;
        part[0x1180 / 8] = 1;
        part[0x1198 / 8] = 4;
    }
    let mut members = [first.as_ptr() as usize, second.as_ptr() as usize];
    let base = 0x123 + 0x456 + u64::from(1.25f32.to_bits()) + 0x789;
    let run = |state| f(0x123, state, 0x456, 1.25, 0x789);
    assert_eq!(run(0), 0);
    assert_eq!(run(state.as_ptr() as usize), base); // zero members, no array
    unsafe {
        state
            .as_mut_ptr()
            .cast::<u8>()
            .add(0x94)
            .cast::<u32>()
            .write(2);
    }
    assert_eq!(run(state.as_ptr() as usize), 0); // missing array
    let count = members.len();
    let slots = members.as_mut_ptr();
    state[0x98 / 8] = slots as usize;
    assert_eq!(run(state.as_ptr() as usize), base + 2);
    // Each member missing in turn: written through the address the stub reads them by.
    for index in 0..count {
        // SAFETY: a slot of `members`, inside it.
        unsafe {
            let slot = slots.add(index);
            let saved = slot.read_volatile();
            slot.write_volatile(0);
            assert_eq!(run(state.as_ptr() as usize), 0);
            slot.write_volatile(saved);
        }
    }
    for part in [&mut first, &mut second] {
        for member in [0x1168 / 8, 0x1180 / 8] {
            part[member] = 0;
            assert_eq!(run(state.as_ptr() as usize), 0);
            part[member] = 1;
        }
    }
    assert_eq!(run(state.as_ptr() as usize), base + 2);
    first[0x1180 / 8] = 0;
    first[0x1198 / 8] = 0;
    assert_eq!(run(state.as_ptr() as usize), base + 2); // no physics-dependent work
    for offset in [0x930, 0x934, 0x938] {
        let value = unsafe { first.as_mut_ptr().cast::<u8>().add(offset).cast::<u32>() };
        for (bits, expected) in [(0x80000000u32, base + 2), (0x3F800000, 0), (0x7FC00000, 0)] {
            unsafe {
                value.write(bits);
            }
            assert_eq!(run(state.as_ptr() as usize), expected);
        }
        unsafe {
            value.write(0);
        }
    }
}

#[test]
fn steering_rechecks_physics_and_unwinds_the_actual_frame_on_null() {
    let mut wrapper = STEER_ENTRY.to_vec();
    wrapper.extend_from_slice(&[0xC5, 0xF8, 0x28, 0xC1, 0xB8, 4, 0, 0, 0]);
    // Execute the original two scalar operations after the guarded loads.
    let mut valid = vec![
        0xC4, 0xC1, 0x7A, 0x5C, 0x40, 0x64, 0xC4, 0xC1, 0x7A, 0x58, 0x40, 0x3C, 0x66, 0x41, 0x0F,
        0x7E, 0xC1, 0x4C, 0x01, 0xC8, 0x48, 0x01, 0xD0,
    ];
    valid.extend_from_slice(&STEER_EXIT);
    let h = Harness::new(&wrapper, &valid, &STEER_EXIT, steer);
    let f: extern "system" fn(usize, f32) -> u64 = unsafe { std::mem::transmute(h.0) };
    let mut part = [0usize; 0x1188 / 8];
    part[0x1168 / 8] = 0x12345;
    assert_eq!(f(part.as_ptr() as usize, 1.25), 0);
    let mut physics = [0f32; 0x68 / 4];
    physics[0x64 / 4] = 2.0;
    physics[0x3C / 4] = 4.0;
    part[0x1180 / 8] = physics.as_ptr() as usize;
    assert_eq!(
        f(part.as_ptr() as usize, 1.25),
        0x12345 + 4 + u64::from(3.25f32.to_bits())
    );
    part[0x1180 / 8] = 0; // disappear after an earlier successful admission
    assert_eq!(f(part.as_ptr() as usize, 1.25), 0);
}

#[test]
fn motion_boundary_preserves_arguments_and_bypasses_non_vehicle_pools() {
    // The guard replays the actual prologue. Resume computes a checksum
    // from RCX, R8, R9 and XMM1 and then unwinds that original stack frame.
    let valid = [
        0x66, 0x0F, 0x7E, 0xC8, // movd eax,xmm1
        0x4C, 0x01, 0xC0, 0x4C, 0x01, 0xC8, 0x8B, 0x91, 0x9C, 0, 0, 0, 0x48, 0x01, 0xD0, 0x48,
        0x81, 0xC4, 0x28, 8, 0, 0, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E,
        0x41, 0x5F, 0xC3,
    ];
    let h = Harness::new(&[], &valid, &[0xC3], |resume, _| {
        motion_entry(resume, motion_lookup as *const () as usize)
    });
    let mut entity = [0u32; 40];
    let f: extern "system" fn(usize, f32, usize, usize) -> u64 =
        unsafe { std::mem::transmute(h.0) };
    for handle in [0x40000, 0x40001, 0x60000, 0x20000, 0] {
        entity[0x9C / 4] = handle;
        MOTION_LOOKUPS.store(0, Ordering::SeqCst);
        let result = f(entity.as_ptr() as usize, 1.25, 0x123, 0x456);
        assert_eq!(
            result,
            if handle == 0x40000 {
                0
            } else {
                u64::from(1.25f32.to_bits()) + 0x579 + u64::from(handle)
            }
        );
        assert_eq!(
            MOTION_LOOKUPS.load(Ordering::SeqCst),
            usize::from(handle & 0x3E0000 == 0x40000)
        );
    }
}

#[test]
fn motion_consumer_exits_on_null_or_set_bit_but_runs_when_bit_clear() {
    let wrapper = [0x53, 0x89, 0xCB, 0x48, 0x83, 0xEC, 0x20];
    let end = [0x48, 0x83, 0xC4, 0x20, 0x5B, 0xC3];
    let mut valid = vec![0xB8, 0x55, 0, 0, 0];
    valid.extend_from_slice(&end);
    let mut failure = vec![0x31, 0xC0];
    failure.extend_from_slice(&end);
    let h = Harness::new(&wrapper, &valid, &failure, |resume, fail| {
        motion(resume, fail, later_lookup as *const () as usize)
    });
    unsafe {
        assert_eq!(h.call(0, 0), 0);
        assert_eq!(h.call(1, 0), 0x55); // bit 4 clear
        assert_eq!(h.call(2, 0), 0); // bit 4 set: opposite earlier consumer
    }
}

#[test]
fn common_boundary_skips_invalid_vehicle_but_preserves_peds_and_valid_dispatch() {
    // The actual shared caller's completed prologue, so the native test
    // exercises the failure stack unwind and preserved XMM6/GPRs too.
    let head = [
        0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC,
        0x88, 0, 0, 0, 0xC5, 0xF8, 0x29, 0x74, 0x24, 0x70, 0x8B, 0xB1, 0x9C, 0, 0, 0, 0x48, 0x89,
        0xCB, 0xC5, 0xF8, 0x28, 0xF2, 0x49, 0x89, 0xD6,
    ];
    let mut valid = vec![0x4C, 0x01, 0xE8]; // add rax,r13: both getters' outputs
    valid.extend_from_slice(&BOUNDARY_EPILOGUE);
    let h = Harness::new(&head, &valid, &[0xC3], |resume, _| {
        boundary(
            resume,
            gate_lookup as *const () as usize,
            first_getter as *const () as usize,
            second_getter as *const () as usize,
        )
    });
    let mut entity = [0u32; 40];
    unsafe {
        for handle in [0x40000u32, 0x40001, 0x60000, 0x20000, 0] {
            entity[0x9C / 4] = handle;
            GATE_LOOKUPS.store(0, Ordering::SeqCst);
            FIRST.store(0, Ordering::SeqCst);
            SECOND.store(0, Ordering::SeqCst);
            let result = h.call(entity.as_ptr() as usize, 0xABC);
            if handle == 0x40000 {
                assert_eq!(result, 0);
                assert_eq!(FIRST.load(Ordering::SeqCst), 0);
                assert_eq!(SECOND.load(Ordering::SeqCst), 0);
            } else {
                assert_eq!(result, 33);
                assert_eq!(FIRST.load(Ordering::SeqCst), handle as usize);
                assert_eq!(SECOND.load(Ordering::SeqCst), handle as usize);
            }
            assert_eq!(
                GATE_LOOKUPS.load(Ordering::SeqCst),
                usize::from(handle & 0x3E0000 == 0x40000)
            );
        }
    }
}

#[test]
fn later_consumer_rechecks_lookup_and_preserves_original_flag_branch() {
    // A disappearing component must not be trusted just because the
    // common boundary previously admitted this entity.
    let wrapper = [0x53, 0x89, 0xCB, 0x48, 0x83, 0xEC, 0x20];
    let end = [0x48, 0x83, 0xC4, 0x20, 0x5B, 0xC3];
    let mut valid = vec![0x0D, 0, 0, 1, 0];
    valid.extend_from_slice(&end);
    let h = Harness::new(&wrapper, &valid, &end, |resume, fail| {
        second_vehicle(resume, fail, later_lookup as *const () as usize)
    });
    unsafe {
        assert_eq!(h.call(0, 0), 0);
        assert_eq!(h.call(1, 0), 8);
        assert_eq!(h.call(2, 0), 0x10004);
    }
}

#[test]
fn vehicle_null_disabled_and_valid_paths() {
    // Save RSI; supply RAX=arg1, RSI=arg2. Return the original AL/CL loads.
    let h = Harness::new(
        &[0x56, 0x48, 0x89, 0xC8, 0x48, 0x89, 0xD6],
        &[
            0x0F, 0xB6, 0xC0, 0x0F, 0xB6, 0xC9, 0xC1, 0xE1, 8, 0x09, 0xC8, 0x5E, 0xC3,
        ],
        &[0xB8, 0, 0, 1, 0, 0x5E, 0xC3],
        vehicle,
    );
    unsafe {
        assert_eq!(h.call(0, 0), 0x10000);
        let mut object = [0u8; 0x29];
        assert_eq!(h.call(object.as_ptr() as usize, 0), 0x10000);
        let mut entity = [0u8; 0x37];
        entity[0x31] = 0xA5;
        entity[0x36] = 0x5A;
        object[0x28] = 4;
        assert_eq!(
            h.call(object.as_ptr() as usize, entity.as_ptr() as usize),
            0x5AA5
        );
        object[0x28] = 0xFB;
        assert_eq!(h.call(object.as_ptr() as usize, 0), 0x10000);
    }
}

#[test]
fn setup_rejects_partial_allocations_and_replays_both_float_loads() {
    // Save RDI; supply the state object. Valid returns both float bit patterns.
    let h = Harness::new(
        &[0x57, 0x48, 0x89, 0xCF],
        &[
            0xC5, 0xF9, 0x7E, 0xC8, 0xC5, 0xF9, 0x7E, 0xD2, 0x48, 0xC1, 0xE2, 32, 0x48, 0x09, 0xD0,
            0x5F, 0xC3,
        ],
        &[0xB8, 0, 0, 1, 0, 0x5F, 0xC3],
        setup,
    );
    let mut state = [0u64; 0x690 / 8];
    // +66Ch straddles a qword; write the values explicitly.
    unsafe {
        let p = state.as_mut_ptr().cast::<u8>();
        p.add(0x66C).cast::<u32>().write_unaligned(0x3F800000);
        p.add(0x670).cast::<u32>().write_unaligned(0x40000000);
        for (a, b) in [(0, 0), (1, 0), (0, 1)] {
            state[0x590 / 8] = a;
            state[0x598 / 8] = b;
            assert_eq!(h.call(state.as_ptr() as usize, 0), 0x10000);
        }
        state[0x590 / 8] = 1;
        state[0x598 / 8] = 1;
        assert_eq!(h.call(state.as_ptr() as usize, 0), 0x400000003F800000);
    }
}

#[test]
fn record_preserves_unsigned_comparison_flags() {
    // SBB returns -1 iff the original comparison sets carry (status 3/4).
    let h = Harness::new(
        &[0x57, 0x48, 0x89, 0xCF],
        &[0x19, 0xC0, 0x5F, 0xC3],
        &[0xB8, 0, 0, 1, 0, 0x5F, 0xC3],
        record,
    );
    let mut state = [0u64; 0x600 / 8];
    let mut item = [0u32; 10];
    unsafe {
        assert_eq!(h.call(state.as_ptr() as usize, 0), 0x10000);
        state[0x590 / 8] = item.as_ptr() as u64;
        for status in [0, 1, 2, 3, 4, 5, u32::MAX] {
            item[8] = status;
            assert_eq!(
                h.call(state.as_ptr() as usize, 0),
                if status == 3 || status == 4 {
                    u32::MAX as u64
                } else {
                    0
                }
            );
        }
    }
}

#[test]
fn array_checks_base_and_preserves_indexed_record_semantics() {
    // Supply RAX=base,RDX=record offset; return status-3 on the valid branch.
    let h = Harness::new(
        &[0x48, 0x89, 0xC8],
        &[0x44, 0x89, 0xC0, 0xC3],
        &[0xB8, 0, 0, 1, 0, 0xC3],
        array,
    );
    let mut items = [0u32; 20];
    unsafe {
        assert_eq!(h.call(0, 0), 0x10000);
        items[8] = 3;
        items[18] = 4;
        assert_eq!(h.call(items.as_ptr() as usize, 0), 0);
        assert_eq!(h.call(items.as_ptr() as usize, 40), 1);
        for status in [0, 1, 2, 5, u32::MAX] {
            items[8] = status;
            assert_eq!(h.call(items.as_ptr() as usize, 0), 0x10000);
        }
    }
}

#[test]
fn second_array_loop_checks_base_and_preserves_record_extent() {
    let h = Harness::new(
        &[0x56, 0x48, 0x89, 0xCE, 0xB9, 1, 0, 0, 0],
        &[0x48, 0x89, 0xC8, 0x5E, 0xC3],
        &[0xB8, 0, 0, 1, 0, 0x5E, 0xC3],
        array_scan,
    );
    let mut state = [0u64; 0x600 / 8];
    unsafe {
        assert_eq!(h.call(state.as_ptr() as usize, 0), 0x10000);
        state[0x598 / 8] = 1;
        assert_eq!(h.call(state.as_ptr() as usize, 0), 40);
        assert_eq!(h.call(state.as_ptr() as usize, 2), 120);
    }
}

// The guards of a vehicle part's update, the ranked parts, a vehicle's record and what owners
// hold: from FasterMP commits 961e3dcc, bcd2830b, b3d64bc3 and b9c248fb
// (`mods/sixm/src/native_guards.rs` tests), changed by the ROME VI contributors, 2026: the stubs
// count nothing, so the tests check only the way each call takes, and nothing is timed.

static MAP_INSIDE: AtomicUsize = AtomicUsize::new(0);
static MAP_MOST_INSIDE: AtomicUsize = AtomicUsize::new(0);
static MAP_RUNS: AtomicUsize = AtomicUsize::new(0);
/// What the job does from there: works on the map its argument names.
extern "system" fn use_map(job: *const u32) -> u64 {
    MAP_MOST_INSIDE.fetch_max(
        MAP_INSIDE.fetch_add(1, Ordering::SeqCst) + 1,
        Ordering::SeqCst,
    );
    for _ in 0..200 {
        std::hint::spin_loop();
    }
    MAP_RUNS.fetch_add(1, Ordering::SeqCst);
    MAP_INSIDE.fetch_sub(1, Ordering::SeqCst);
    // SAFETY: the job's first word, which the test gives.
    u64::from(unsafe { job.read() })
}

#[test]
fn owner_map_jobs_run_one_at_a_time() {
    use super::owners::{OWNER_READ_BYTES, serial};
    let lock = std::sync::atomic::AtomicU32::new(0);
    // After the reader's own head (three pushes, 20h, its compare): the map's work, then the
    // head's frame given back.
    let on = [
        &[0x48, 0x89, 0xC9][..],
        &call(use_map as *const () as usize),
        &[0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3],
    ]
    .concat();
    let h = Harness::new(&[], &on, &[0xC3], |resume, _| {
        serial(
            &OWNER_READ_BYTES,
            resume,
            lock.as_ptr() as usize,
            nap as *const () as usize,
        )
    });
    let at = h.0 as usize;
    let run = move |job: usize| {
        // SAFETY: the harness's stub, a function of one argument.
        let f: extern "system" fn(usize) -> u64 = unsafe { std::mem::transmute(at) };
        f(job)
    };
    let job = [0x1234u32, 0];
    let j = job.as_ptr() as usize;
    assert_eq!(run(j), 0x1234, "the function's answer comes back");
    const ROUNDS: usize = 2000;
    const THREADS: usize = 8;
    let start = std::sync::Barrier::new(THREADS);
    MAP_RUNS.store(0, Ordering::SeqCst);
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| {
                for _ in 0..ROUNDS {
                    start.wait();
                    assert_eq!(run(j), 0x1234);
                }
            });
        }
    });
    assert_eq!(
        (
            MAP_RUNS.load(Ordering::SeqCst),
            MAP_MOST_INSIDE.load(Ordering::SeqCst)
        ),
        (THREADS * ROUNDS, 1)
    );
    assert_eq!(lock.load(Ordering::SeqCst), 0);
    // A holder that faulted and never gave it back: taken over, then free.
    lock.store(1, Ordering::SeqCst);
    assert_eq!(run(j), 0x1234);
    assert_eq!(lock.load(Ordering::SeqCst), 0);
}

#[test]
fn a_part_with_no_room_left_in_the_list_is_not_ranked() {
    use super::parts::rank;
    // push rbp, rdi, r13, r14; R13 the entries so far (first argument), the list's room the
    // second (RDI 0, RBP-40h at room*16); the part flags read at R14+30h, RCX 0.
    let wrapper = [
        0x55, 0x57, 0x41, 0x55, 0x41, 0x56, 0x49, 0x89, 0xCD, 0x48, 0x89, 0xD5, 0x48, 0xC1, 0xE5,
        0x04, 0x48, 0x83, 0xC5, 0x40, 0x31, 0xFF, 0x31, 0xC9, 0x49, 0x89, 0xE6,
    ];
    let back = [0x41, 0x5E, 0x41, 0x5D, 0x5F, 0x5D, 0xC3];
    let added = [&[0x4C, 0x89, 0xE8][..], &back].concat(); // mov rax,r13: one more
    let next = [&[0xB8, 0x55, 0, 0, 0][..], &back].concat();
    let h = Harness::new(&wrapper, &added, &next, rank);
    for (so_far, room, answer) in [
        (0, 4, 1),
        (3, 4, 4),
        (0, 1, 1),
        (4, 4, 0x55),
        (9, 4, 0x55),
        (0, 0, 0x55),
    ] {
        // SAFETY: the harness's code, with only its own frame.
        assert_eq!(
            unsafe { h.call(so_far, room) },
            answer,
            "{so_far} of {room}"
        );
    }
}

#[test]
fn a_record_whose_owner_went_answers_nothing() {
    use super::owners::{RECORD_OWNER_NONE_BYTES, record_owner};
    // push rsi; push rdi; sub rsp,28h. Found: the owner's handle plus the slot (ESI).
    let wrapper = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28];
    let found = [&[0x8D, 0x04, 0x31][..], &RECORD_OWNER_NONE_BYTES].concat(); // lea eax,[rcx+rsi]
    let h = Harness::new(&wrapper, &found, &RECORD_OWNER_NONE_BYTES, record_owner);
    let mut owner = [0u32; 0xA0 / 4];
    owner[0x9C / 4] = 0xBEE0;
    let mut record = [0usize; 4];
    record[2] = owner.as_ptr() as usize;
    // SAFETY: the stand-ins are ours and live for the calls.
    assert_eq!(unsafe { h.call(record.as_ptr() as usize, 7) }, 0xBEE7);
    record[2] = 0;
    // SAFETY: as above.
    assert_eq!(unsafe { h.call(record.as_ptr() as usize, 7) }, 0);
}

#[test]
fn a_person_without_a_record_of_tasks_is_getting_into_nothing() {
    use super::owners::{ENTERING_NOTHING_BYTES, entering};
    /// Where the record keeps its list.
    const LIST_AT: usize = 0x650;
    extern "system" fn lookup(list: usize, task: u32) -> usize {
        list + task as usize
    }
    // push rsi; push rdi; push rbx; sub rsp,20h; mov rax,rcx (the record: the first argument).
    let wrapper = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xC8];
    let nothing = [&[0x31, 0xC0][..], &ENTERING_NOTHING_BYTES].concat(); // xor eax,eax
    let h = Harness::new(
        &wrapper,
        &ENTERING_NOTHING_BYTES,
        &nothing,
        |resume, out| entering(resume, out, lookup as *const () as usize),
    );
    let mut record = [0usize; LIST_AT / size_of::<usize>() + 1];
    // SAFETY: the stand-ins are ours and live for the calls.
    unsafe {
        assert_eq!(h.call(0, 0), 0, "no record");
        assert_eq!(h.call(record.as_ptr() as usize, 0), 0, "no list");
        record[LIST_AT / size_of::<usize>()] = 0x1000;
        assert_eq!(h.call(record.as_ptr() as usize, 0), 0x109D);
    }
}

#[test]
fn an_update_whose_handle_went_marks_nothing() {
    use super::owners::handle;
    // push rdi; RDI the pages (second argument), and from the handle (first): EAX the handle,
    // EDX its page, ECX its generation; R9D the generation's place, as the update has them.
    let wrapper = [
        0x57, 0x48, 0x89, 0xD7, 0x89, 0xC8, 0x89, 0xCA, 0xC1, 0xEA, 0x11, 0x83, 0xE2, 0x1F, 0xC1,
        0xE9, 0x16, 0x41, 0xB9, 0x11, 0x0A, 0, 0,
    ];
    let end = [0x5F, 0xC3]; // pop rdi; ret
    let h = Harness::new(&wrapper, &[0xCC], &end, |_, end| handle(end));
    // Page 3: four objects of 100h, slot 2 of generation 5, flag 1.
    let items = vec![0u32; 4 * 0x40];
    let mut generations = [0u32; 4];
    generations[2] = (5 << 17) | 1;
    let page = [
        items.as_ptr() as usize,
        0x100,
        0,
        0,
        0,
        generations.as_ptr() as usize,
        1,
    ];
    let mut pages = [0usize; 32];
    pages[3] = page.as_ptr() as usize;
    // SAFETY: a word of the stand-in objects.
    let mark =
        |items: &Vec<u32>| unsafe { items.as_ptr().add(2 * 0x40 + 0xEC / 4).read_volatile() };
    let ours = (5 << 22) | (3 << 17) | 2;
    // SAFETY: the stand-ins are ours and live for the calls.
    unsafe { h.call(ours, pages.as_ptr() as usize) };
    assert_eq!(mark(&items), 2, "marked");
    // SAFETY: as above.
    unsafe { h.call((6 << 22) | (3 << 17) | 2, pages.as_ptr() as usize) };
    assert_eq!(
        mark(&items),
        2,
        "another generation: no object, nothing written"
    );
    pages[3] = 0;
    // SAFETY: as above.
    unsafe { h.call(ours, pages.as_ptr() as usize) };
}

#[test]
fn a_part_whose_entity_went_takes_the_way_for_another_kind() {
    use super::parts::link;
    // push r14; mov rax,rcx (the part). On: the entity's +9Ch; other: 55h.
    let wrapper = [0x41, 0x56, 0x48, 0x89, 0xC8];
    let on = [0x89, 0xC8, 0x41, 0x5E, 0xC3]; // mov eax,ecx; pop r14; ret
    let other = [0xB8, 0x55, 0, 0, 0, 0x41, 0x5E, 0xC3];
    let h = Harness::new(&wrapper, &on, &other, link);
    let mut entity = [0u32; 0xA0 / 4];
    entity[0x9C / 4] = 0xBEEF;
    let mut part = [0usize; 0x118 / 8];
    part[0x110 / 8] = entity.as_ptr() as usize;
    // SAFETY: the stand-ins are ours and live for the calls.
    assert_eq!(unsafe { h.call(part.as_ptr() as usize, 0) }, 0xBEEF);
    part[0x110 / 8] = 0;
    // SAFETY: as above.
    assert_eq!(unsafe { h.call(part.as_ptr() as usize, 0) }, 0x55);
}

#[test]
fn a_part_whose_entity_went_is_not_of_kind_two() {
    use super::parts::kind;
    let wrapper = [0x48, 0x89, 0xC8]; // mov rax,rcx
    let h = Harness::new(
        &wrapper,
        &[0xB8, 1, 0, 0, 0, 0xC3],
        &[0xB8, 2, 0, 0, 0, 0xC3],
        kind,
    );
    let mut entity = [0u8; 0x40];
    let mut part = [0usize; 0x118 / 8];
    part[0x110 / 8] = entity.as_mut_ptr() as usize;
    for (entity_kind, way) in [(2u8, 1), (3, 2), (0, 2)] {
        entity[0x30] = entity_kind;
        // SAFETY: the stand-ins are ours and live for the calls.
        assert_eq!(unsafe { h.call(part.as_ptr() as usize, 0) }, way);
    }
    part[0x110 / 8] = 0;
    // SAFETY: as above.
    assert_eq!(unsafe { h.call(part.as_ptr() as usize, 0) }, 2);
}

extern "system" fn near_lookup(id: u32) -> usize {
    id as usize + 1
}

#[test]
fn a_part_whose_entity_went_finds_nothing_near() {
    use super::parts::near;
    // push rbx; push rdi; sub rsp,48h; mov rbx,rcx; mov [rsp+40h],rdx: the entity, and the part
    // where the update keeps it.
    let wrapper = [
        0x53, 0x57, 0x48, 0x83, 0xEC, 0x48, 0x48, 0x89, 0xCB, 0x48, 0x89, 0x54, 0x24, 0x40,
    ];
    let end = [0x48, 0x83, 0xC4, 0x48, 0x5F, 0x5B, 0xC3];
    let on = [&[0x48, 0x89, 0xF8][..], &end].concat(); // mov rax,rdi: what was found
    // The end: what RAX holds there, RDI none (hang if not).
    let none = [&[0x48, 0x85, 0xFF, 0x75, 0xFE][..], &end].concat();
    let h = Harness::new(&wrapper, &on, &none, |resume, none| {
        near(resume, none, near_lookup as *const () as usize)
    });
    let mut entity = [0u32; 0xA0 / 4];
    entity[0x9C / 4] = 7;
    // SAFETY: the stand-in is ours and lives for the calls.
    assert_eq!(unsafe { h.call(entity.as_ptr() as usize, 0x1234) }, 8);
    // SAFETY: as above.
    assert_eq!(unsafe { h.call(0, 0x1234) }, 0x1234);
}

#[test]
fn a_part_whose_body_went_ends_its_update() {
    use super::parts::body;
    // push rbx; mov rax,rcx; mov rbx,rdx: the part and its body.
    let wrapper = [0x53, 0x48, 0x89, 0xC8, 0x48, 0x89, 0xD3];
    // On: what the title's own call is given: RAX (the body's vtable) plus RDX (the handle) plus
    // R8B, and RCX the body (hang if not).
    let on = [
        0x48, 0x39, 0xD9, 0x75, 0xFE, // cmp rcx,rbx; jnz $
        0x48, 0x01, 0xD0, 0x45, 0x0F, 0xB6, 0xC0, 0x4C, 0x01,
        0xC0, // add rax,rdx; movzx r8d,r8b; add rax,r8
        0x5B, 0xC3, // pop rbx; ret
    ];
    let none = [0xB8, 0x55, 0, 0, 0, 0x5B, 0xC3];
    let h = Harness::new(&wrapper, &on, &none, body);
    let mut part = [0usize; 0x120 / 8];
    part[0x118 / 8] = 0x30;
    let physics = [0x1000usize];
    // SAFETY: the stand-ins are ours and live for the calls.
    assert_eq!(
        unsafe { h.call(part.as_ptr() as usize, physics.as_ptr() as usize) },
        0x1031
    );
    part[0x118 / 8] = 0xFFFF_FFFF_0000_0000;
    // SAFETY: as above.
    assert_eq!(unsafe { h.call(part.as_ptr() as usize, 0) }, 0x55);
}

#[test]
fn a_vehicle_with_no_record_is_as_one_with_no_entries() {
    use super::parts::record;
    // push r14; push r15; sub rsp,28h; mov r14,rcx (the record)
    let wrapper = [
        0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x49, 0x89, 0xCE,
    ];
    let end = [0x48, 0x83, 0xC4, 0x28, 0x41, 0x5F, 0x41, 0x5E, 0xC3];
    let valid = [&[0x41, 0x8B, 0x86, 0x58, 2, 0, 0][..], &end].concat(); // mov eax,[r14+258h]
    let none = [&[0xB8, 0xFF, 0xFF, 0xFF, 0xFF][..], &end].concat(); // mov eax,-1
    let h = Harness::new(&wrapper, &valid, &none, record);
    let mut entries = [0u32; 0x260 / 4];
    // SAFETY: the stand-in is ours and lives for the calls.
    unsafe {
        assert_eq!(h.call(0, 0) as u32, u32::MAX, "no record");
        assert_eq!(
            h.call(entries.as_ptr() as usize, 0) as u32,
            u32::MAX,
            "no entries"
        );
        entries.as_mut_ptr().add(0x258 / 4).write_volatile(3);
        assert_eq!(
            h.call(entries.as_ptr() as usize, 0) as u32,
            3,
            "on with the entries"
        );
    }
}

extern "system" fn is_a(_: usize, kind: u32) -> u64 {
    if kind == 0x342F_B499 { 0xAB } else { 0xEE }
}
extern "system" fn not_this(_: usize, _: u32) -> u64 {
    0xCD
}

#[test]
fn a_task_link_to_a_freed_object_takes_the_way_for_no_link() {
    use super::owners::{Range, TASK_CALL, task_link};
    // push r14; mov r14,rcx; sub rsp,20h. On: the title's own call [rax+8].
    let wrapper = [0x41, 0x56, 0x49, 0x89, 0xCE, 0x48, 0x83, 0xEC, 0x20];
    let end = [0x48, 0x83, 0xC4, 0x20, 0x41, 0x5E, 0xC3];
    let on = [&TASK_CALL[..], &end].concat();
    let none = [&[0xB8, 0x55, 0, 0, 0][..], &end].concat();
    #[repr(align(16))]
    struct Tables([usize; 8]);
    let mut tables = Tables([0; 8]);
    let (a, b) = (is_a as *const () as usize, not_this as *const () as usize);
    tables.0[1] = a; // a vtable at 0, its type check at +8
    tables.0[5] = b; // another at 20h whose entry is the stop
    let t = tables.0.as_ptr() as usize;
    let vtables = Range {
        from: t,
        to: t + 0x30,
    };
    let code = Range {
        from: a.min(b),
        to: a.max(b) + 1,
    };
    let h = Harness::new(&wrapper, &on, &none, |call_at, none| {
        task_link(call_at, none, &vtables, &code, b)
    });
    let mut object = [t, 0];
    let mut controller = [0usize; 4];
    // SAFETY: the stand-ins are ours and live for the calls.
    let run = |controller: &[usize; 4]| unsafe { h.call(controller.as_ptr() as usize, 0) };
    assert_eq!(run(&controller), 0x55, "no link: the title's own way");
    controller[3] = object.as_ptr() as usize;
    assert_eq!(
        run(&controller),
        0xAB,
        "a live object's check runs, with its type"
    );
    let wild = [
        0x30usize,
        8,
        0x1_0000_0000,
        t + 0x20,
        t + 0x30,
        t + 0x18 + 4,
    ];
    let slot = object.as_mut_ptr();
    for vtable in wild {
        // SAFETY: the stand-in object's first word.
        unsafe { slot.write_volatile(vtable) };
        assert_eq!(run(&controller), 0x55, "vtable {vtable:#x}");
    }
    // An entry outside the code.
    // SAFETY: words of the stand-ins.
    unsafe {
        tables.0.as_mut_ptr().add(3).write_volatile(0x1234);
        slot.write_volatile(t + 0x10);
    }
    assert_eq!(run(&controller), 0x55);
}

// The guards for links read again and for a person's task teardown: from FasterMP commit
// 0f6b34fe (`mods/sixm/src/native_guards.rs` and `mods/sixm/src/crashfix.rs` tests), changed
// by the ROME VI contributors, 2026: the stubs count nothing, so the tests check only the way
// each call takes.

#[test]
fn a_body_link_cleared_meanwhile_is_read_once_and_takes_the_way_without_one() {
    use super::reread::body_link;
    // sub rsp,18h; movdqu [rsp],xmm9 (kept for the caller); mov rax,rdx
    let wrapper = [
        0x48, 0x83, 0xEC, 0x18, 0xF3, 0x44, 0x0F, 0x7F, 0x0C, 0x24, 0x48, 0x89, 0xD0,
    ];
    // movdqu xmm9,[rsp]; add rsp,18h; ret
    let back = [
        0xF3, 0x44, 0x0F, 0x6F, 0x0C, 0x24, 0x48, 0x83, 0xC4, 0x18, 0xC3,
    ];
    let valid = [&[0x48, 0x89, 0xC8, 0x48, 0x01, 0xD0][..], &back].concat(); // the link + the byte
    let none = [&[0x48, 0x89, 0xC8, 0x48, 0xF7, 0xD8][..], &back].concat(); // -rcx: the object kept
    let h = Harness::new(&wrapper, &valid, &none, body_link);
    let mut body = [0usize; 8];
    let mut part = [0u8; 0x390];
    part[0x38C] = 7;
    let object = body.as_ptr() as usize;
    // SAFETY: the stand-ins are ours and live for the calls; the stub reads through them.
    unsafe {
        assert_eq!(
            h.call(object, part.as_mut_ptr() as usize),
            object.wrapping_neg() as u64
        );
        body.as_mut_ptr().add(0x20 / 8).write_volatile(0x1000);
        assert_eq!(h.call(object, part.as_mut_ptr() as usize), 0x1007);
    }
}

extern "system" fn resolve(handle: u64) -> usize {
    if handle == 0 {
        0
    } else {
        handle as usize + 0x100
    }
}
#[test]
fn a_gone_target_answers_as_the_wrapper_does_for_one() {
    use super::reread::target;
    let wrapper = [0x56, 0x48, 0x83, 0xEC, 0x20]; // push rsi; sub rsp,20h
    let end = [0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3];
    let h = Harness::new(&wrapper, &end, &end, |resume, out| {
        target(resume, out, resolve as *const () as usize)
    });
    let mut entity = [0usize; 0xD2];
    // SAFETY: as above.
    unsafe {
        assert_eq!(h.call(entity.as_ptr() as usize, 0) & 0xFF, 1, "gone: yes");
        entity.as_mut_ptr().add(0x688 / 8).write_volatile(5);
        assert_eq!(h.call(entity.as_ptr() as usize, 0), 0x105, "there: on");
    }
}

extern "system" fn bone(link: usize, handle: u64) -> usize {
    link + handle as usize
}
#[test]
fn a_bone_target_whose_entity_or_link_is_missing_adds_nothing() {
    use super::reread::bone_target;
    // push rbx; sub rsp,20h; mov rax,rcx (the table); rdx stays the handle
    let wrapper = [0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xC8];
    let end = [0x48, 0x83, 0xC4, 0x20, 0x5B, 0xC3];
    let none = [&[0xB8, 0xFF, 0xFF, 0xFF, 0xFF][..], &end].concat(); // mov eax,-1
    let h = Harness::new(&wrapper, &end, &none, |resume, none| {
        bone_target(resume, none, bone as *const () as usize)
    });
    let mut table = [0usize; 16];
    let mut entity = [0usize; 8];
    let handle = 0x0007_0003usize; // generation 7, slot 3
    // SAFETY: as above.
    unsafe {
        let table_at = table.as_ptr() as usize;
        assert_eq!(h.call(table_at, handle) as u32, u32::MAX, "an empty slot");
        table
            .as_mut_ptr()
            .add(3 * 2)
            .write_volatile(entity.as_mut_ptr() as usize);
        assert_eq!(h.call(table_at, handle) as u32, u32::MAX, "no link");
        entity.as_mut_ptr().add(0x20 / 8).write_volatile(0x5000);
        assert_eq!(h.call(table_at, handle), 0x5000 + handle as u64);
    }
}

#[test]
fn a_list_with_no_processor_gives_no_record() {
    use super::reread::submit;
    // push rsi; sub rsp,30h; mov rsi,rcx (the list)
    let wrapper = [0x56, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x89, 0xCE];
    let end = [0x48, 0x83, 0xC4, 0x30, 0x5E, 0xC3];
    let valid = [&[0x48, 0x8B, 0x40, 0x08][..], &end].concat(); // mov rax,[rax+8]
    let none = [&[0x48, 0xC7, 0xC0, 0xFF, 0xFF, 0xFF, 0xFF][..], &end].concat(); // mov rax,-1
    let h = Harness::new(&wrapper, &valid, &none, submit);
    let table = [0usize, 0x77];
    let processor = [table.as_ptr() as usize];
    let mut list = [0usize; 4];
    // SAFETY: as above.
    unsafe {
        assert_eq!(h.call(list.as_ptr() as usize, 0), u64::MAX, "no processor");
        list.as_mut_ptr()
            .add(0x18 / 8)
            .write_volatile(processor.as_ptr() as usize);
        assert_eq!(
            h.call(list.as_ptr() as usize, 0),
            0x77,
            "on to the processor"
        );
    }
}

static SET_ARGS: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];
extern "system" fn fake_set(owner: usize, link: usize) {
    SET_ARGS[0].fetch_add(1, Ordering::SeqCst);
    SET_ARGS[1].store(owner, Ordering::SeqCst);
    SET_ARGS[2].store(link, Ordering::SeqCst);
}
static CLEARED: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
extern "system" fn fake_clear(owner: usize) {
    CLEARED[0].fetch_add(1, Ordering::SeqCst);
    CLEARED[1].store(owner, Ordering::SeqCst);
}
/// A stand-in owner's address, never read.
const OWNER: usize = 0x1234_5678_9ABC_DEF0;
/// Where in the teardown's memory the second site's stand-in starts.
const CLEAR_STAND_IN: usize = 0x100;
/// Where in it the first site goes on (`resume`).
const SET_RESUME: usize = 0x80;

#[test]
fn a_task_teardown_without_an_owner_sets_and_clears_no_link() {
    use super::teardown::{ENTRY_BYTES, clear, set};
    let page = kernel::allocate(HARNESS, kernel::EXECUTE_READWRITE);
    assert!(!page.is_null());
    let h = Harness(page);
    // SAFETY: the page is ours; only the stand-ins and the stubs run in it.
    unsafe {
        let at = |offset: usize| page.add(offset);
        // Site 1: the title's prologue, the stub; on at `resume`: return rsi, epilogue.
        let mut first = ENTRY_BYTES.to_vec();
        first.extend_from_slice(&set(
            at(SET_RESUME) as usize,
            fake_set as *const () as usize,
        ));
        let resume = [
            0x48, 0x89, 0xF0, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0x41, 0x5F,
            0xC3,
        ];
        // Site 2: the prologue; mov rsi,rdx; the stub.
        let mut second = vec![
            0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xD6,
        ];
        second.extend_from_slice(&clear(fake_clear as *const () as usize));
        for (offset, bytes) in [
            (0, first.as_slice()),
            (SET_RESUME, &resume),
            (CLEAR_STAND_IN, &second),
        ] {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at(offset), bytes.len());
        }
        kernel::flush(page, HARNESS);
        let run_set: extern "system" fn(usize, usize) -> usize = std::mem::transmute(page);
        let run_clear: extern "system" fn(usize, usize) = std::mem::transmute(at(CLEAR_STAND_IN));
        let object = [0u64; 16];
        let mut no_owner = [0usize; 8];
        let mut owner = [0usize; 8];
        owner[0x20 / 8] = OWNER;
        let task = object.as_ptr() as usize;
        assert_ne!(
            run_set(task, no_owner.as_mut_ptr() as usize),
            no_owner.as_ptr() as usize
        );
        assert_eq!(SET_ARGS[0].load(Ordering::SeqCst), 0);
        assert_eq!(
            run_set(task, owner.as_mut_ptr() as usize),
            owner.as_ptr() as usize
        );
        assert_eq!(SET_ARGS[0].load(Ordering::SeqCst), 1);
        assert_eq!(SET_ARGS[1].load(Ordering::SeqCst), OWNER);
        assert_eq!(SET_ARGS[2].load(Ordering::SeqCst), task + 0x28);
        run_clear(task, no_owner.as_mut_ptr() as usize);
        assert_eq!(CLEARED[0].load(Ordering::SeqCst), 0);
        run_clear(task, owner.as_mut_ptr() as usize);
        assert_eq!(CLEARED[0].load(Ordering::SeqCst), 1);
        assert_eq!(CLEARED[1].load(Ordering::SeqCst), OWNER);
    }
    drop(h);
}

static MATCH_ARGS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
extern "system" fn listener_match(listener: usize, owner: usize) -> u64 {
    MATCH_ARGS[0].fetch_add(1, Ordering::SeqCst);
    MATCH_ARGS[1].store(listener, Ordering::SeqCst);
    MATCH_ARGS[2].store(owner, Ordering::SeqCst);
    // Only AL counts.
    0xABCD_EF00 | MATCH_ARGS[3].load(Ordering::SeqCst) as u64
}
#[test]
fn the_owner_match_is_the_titles_function_with_an_owner_check() {
    use super::teardown::owner_match;
    let h = Harness::new(&[], &[], &[], |_, _| Vec::new());
    let stub = owner_match(listener_match as *const () as usize);
    // SAFETY: the harness's page holds only the stub, run as the whole function.
    unsafe {
        std::ptr::copy_nonoverlapping(stub.as_ptr(), h.0, stub.len());
        kernel::flush(h.0, HARNESS);
        let run: extern "system" fn(usize, usize, usize) -> u32 = std::mem::transmute(h.0);
        assert_eq!(run(1, 0, 3) & 0xFF, 0, "no listener: no");
        assert_eq!(run(0, 2, 3) & 0xFF, 1, "no first: yes without asking");
        assert_eq!(run(1, 2, 0) & 0xFF, 0, "no owner: no, never passed on");
        assert_eq!(MATCH_ARGS[0].load(Ordering::SeqCst), 0);
        MATCH_ARGS[3].store(1, Ordering::SeqCst);
        assert_eq!(run(0x11, 0x22, 0x33) & 0xFF, 1);
        assert_eq!(MATCH_ARGS[1].load(Ordering::SeqCst), 0x11);
        assert_eq!(MATCH_ARGS[2].load(Ordering::SeqCst), 0x33);
        MATCH_ARGS[3].store(0, Ordering::SeqCst);
        assert_eq!(run(0x11, 0x22, 0x33) & 0xFF, 0);
        assert_eq!(MATCH_ARGS[0].load(Ordering::SeqCst), 2);
    }
}
