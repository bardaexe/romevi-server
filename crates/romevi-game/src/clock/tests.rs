// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7: the tests of
// `mods/sixm/src/live_pause.rs` and `mods/sixm/src/slow_time.rs`. Changed by the ROME VI
// contributors, 2026: the hooks read their code with the tests' own reader, and when the
// clock is shared is the framework's test, not these.

//! The clock's hooks, run: the pause token's hook in front of a stand-in for the rest of the
//! title's function, and each slow-motion hook between a caller that sets the registers and
//! flags the title would and a `ret` it goes back to.

use super::slow_time::*;
use std::time::{Duration, Instant};

/// A page of memory.
#[cfg(all(windows, target_arch = "x86_64"))]
const PAGE: usize = 4096;

#[test]
fn a_menu_is_open_as_long_as_it_asks_and_a_moment_more() {
    let asked = Instant::now();
    let after = |ms| asked + Duration::from_millis(ms);
    assert!(!super::still_open(None, asked), "never asked");
    assert!(super::still_open(Some(asked), after(100)), "a slow frame");
    assert!(!super::still_open(Some(asked), after(500)), "closed");
}

#[test]
fn a_hold_is_logged_once_however_long_it_lasts() {
    assert!(starts_a_hold(None), "the first");
    assert!(
        !starts_a_hold(Some(Duration::from_millis(33))),
        "the same hold"
    );
    assert!(starts_a_hold(Some(Duration::from_secs(5))), "another");
}

#[test]
fn the_hooks_are_the_bytes_they_replace_on_this_build() {
    assert_eq!(
        &OPENS_EXPECT[..2],
        &[0xC7, 0x05],
        "mov dword [rip+...], imm32"
    );
    assert_eq!(&OPENS_EXPECT[6..10], &SLOW.to_le_bytes(), "0.1");
    assert_eq!(f32::from_bits(SLOW), 0.1);
    assert_eq!(f32::from_bits(FULL), 1.0);
    // Both write the speed: the displacement, from the end of each
    // instruction, lands on it.
    let rel = |at: usize, end: usize, d: &[u8]| {
        at + end + i32::from_le_bytes(d.try_into().unwrap()) as usize
    };
    assert_eq!(rel(OPENS_AT, 10, &OPENS_EXPECT[2..6]), SPEED);
    assert_eq!(rel(OPENS_AT, 17, &OPENS_EXPECT[12..16]), FASTEST_WINS);
    assert_eq!(
        &EASES_EXPECT[14..18],
        &[0xC5, 0xFA, 0x11, 0x0D],
        "vmovss [rip+...], xmm1"
    );
    assert_eq!(rel(EASES_AT, 22, &EASES_EXPECT[18..22]), SPEED);
    assert_eq!(
        &SCRIPTS_EXPECT[..4],
        &[0xC5, 0xFA, 0x11, 0x05],
        "vmovss [rip+...], xmm0"
    );
    assert_eq!(rel(SCRIPTS_AT, 8, &SCRIPTS_EXPECT[4..8]), SCRIPT_SPEED);
    assert_eq!(rel(SCRIPTS_AT, 15, &SCRIPTS_EXPECT[10..14]), FASTEST_WINS);
    assert_eq!(
        &FOCUS_EXPECT[..4],
        &SCRIPTS_EXPECT[..4],
        "vmovss [rip+...], xmm0"
    );
    assert_eq!(rel(FOCUS_AT, 8, &FOCUS_EXPECT[4..8]), FOCUS_SPEED);
    assert_eq!(rel(FOCUS_AT, 15, &FOCUS_EXPECT[10..14]), FASTEST_WINS);
    assert_eq!(
        &CAMERA_EXPECT[..5],
        &[0xC5, 0xFA, 0x10, 0x56, 0x5C],
        "vmovss xmm2, [rsi+5Ch]"
    );
    assert_eq!(rel(CAMERA_AT, 12, &CAMERA_EXPECT[7..11]), FASTEST_WINS);
    assert_eq!(
        &CAMERA_EXPECT[12..16],
        &[0xC5, 0xFA, 0x11, 0x15],
        "vmovss [rip+...], xmm2"
    );
    assert_eq!(rel(CAMERA_AT, 20, &CAMERA_EXPECT[16..20]), CAMERA_SPEED);
    for site in sites(0x1_4000_0000) {
        assert!(
            site.expect.len() >= 14,
            "{}: room for the 14-byte jump",
            site.name
        );
        let s = (site.code)(0x1234_5678);
        assert_eq!(
            &s[..4],
            &[0x9C, 0x51, 0x48, 0xB9],
            "{}: what ours() reads",
            site.name
        );
        assert_eq!(&s[4..12], &0x1234_5678u64.to_le_bytes());
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod pause_hook {
    use super::super::pause::*;
    use super::PAGE;
    use crate::guards::code::jump;
    use crate::guards::kernel;
    use crate::guards::patch::tests::read_own;
    use std::sync::atomic::Ordering;

    /// Executable memory of our own for a test's code.
    fn executable() -> *mut u8 {
        kernel::allocate(PAGE, kernel::EXECUTE_READWRITE)
    }

    /// Calls kept in the notes, as the hook keeps them.
    const KEPT: usize = 16;

    /// Every call goes through here, so all come from one place.
    #[inline(never)]
    fn take(f: extern "system" fn(u8) -> u64, kind: u8) -> u64 {
        // Not as the last thing: a jump would leave the test's own place as the caller.
        std::hint::black_box(f(kind))
    }

    /// A stand-in for the rest of the title's function: gives back the lock
    /// plus the kind it was left with (in `rcx` and `ebx`), and undoes the
    /// first instructions.
    const REST: [u8; 17] = [
        0x48, 0x89, 0xC8, // mov rax, rcx
        0x0F, 0xB6, 0xDB, // movzx ebx, bl: the kind is a byte, as the title reads it
        0x48, 0x01, 0xD8, // add rax, rbx
        0x48, 0x83, 0xC4, 0x30, // add rsp, 30h
        0x5B, 0x5F, 0x5E, // pop rbx; pop rdi; pop rsi
        0xC3, // ret
    ];

    /// Runs the hook's code into `REST`.
    #[test]
    fn the_hook_refuses_only_the_menus_while_online_and_notes_every_call() {
        let rest = REST;
        let mut ring = vec![0u64; 1 + KEPT];
        let mut keep = 0u8;
        let lock = 0x7000_0000usize;
        // SAFETY: executable memory of our own for both pieces of code.
        unsafe {
            let at = executable();
            assert!(!at.is_null());
            let back = at as usize + 0x800;
            std::ptr::copy_nonoverlapping(rest.as_ptr(), at.add(0x800), rest.len());
            let build = |refused: [usize; 2], ring: &mut Vec<u64>, keep: &mut u8| {
                let code = token_stub(
                    ring.as_mut_ptr() as usize,
                    keep as *mut u8 as usize,
                    refused,
                    lock,
                    back,
                );
                assert!(code.len() < 0x800);
                std::ptr::copy_nonoverlapping(code.as_ptr(), at, code.len());
                std::mem::transmute::<*mut u8, extern "system" fn(u8) -> u64>(at)
            };
            // First, where `take` calls from.
            let hook = build([1, 2], &mut ring, &mut keep);
            assert_eq!(take(hook, 1), lock as u64 + 1);
            let from = (ring[1] & 0x00FF_FFFF_FFFF_FFFF) as usize;
            assert_eq!(ring[1] >> 56, 1, "the kind");
            ring.fill(0);
            let online = |keep: &mut u8, on: bool| std::ptr::write_volatile(keep, on as u8);
            // As the map (the second refused caller): refused only online.
            let hook = build([3, from], &mut ring, &mut keep);
            assert_eq!(take(hook, 1), lock as u64 + 1, "offline: a token");
            online(&mut keep, true);
            assert_eq!(take(hook, 1), 0, "online: none");
            assert_eq!(take(hook, 2), 0, "whatever the kind");
            online(&mut keep, false);
            assert_eq!(take(hook, 2), lock as u64 + 2, "offline again");
            // As the pause menu (the first).
            let hook = build([from, 3], &mut ring, &mut keep);
            online(&mut keep, true);
            assert_eq!(take(hook, 1), 0, "the pause menu online");
            // Not a menu: never refused.
            let hook = build([3, 4], &mut ring, &mut keep);
            assert_eq!(take(hook, 1), lock as u64 + 1, "another caller");
            kernel::free(at);
        }
        assert_eq!(ring[0], 6 | 6 << 32, "noted, and slots taken");
        // SAFETY: the ring the hook wrote above.
        let (count, by) = unsafe { callers(ring.as_ptr() as usize, 0) };
        assert_eq!(count, 6);
        let ends: Vec<&str> = by.iter().map(|c| &c[c.find('(').unwrap()..]).collect();
        assert_eq!(
            ends,
            [
                "(kind 1)",
                "(kind 1, refused)",
                "(kind 2)",
                "(kind 2, refused)",
                "(kind 1, refused)",
                "(kind 1)"
            ],
            "latest first"
        );
    }

    /// The framework is replaced while the game runs: the second start finds the hook
    /// the first put in and goes on with its page, whatever answer the copy
    /// before left there, so the new copy's answer is the one read. Unloading
    /// clears it.
    #[test]
    fn a_reload_goes_on_with_the_hook_in_and_its_own_answer() {
        let lock = 0x7000_0000usize;
        let mask = 0x00FF_FFFF_FFFF_FFFF;
        // SAFETY: executable memory of our own: a stand-in for the title's
        // function (its first instructions, then `REST`), hooked as it is.
        unsafe {
            let new_function = || {
                let at = executable();
                assert!(!at.is_null());
                std::ptr::copy_nonoverlapping(TOKEN_EXPECT.as_ptr(), at, TOKEN_EXPECT.len());
                std::ptr::copy_nonoverlapping(REST.as_ptr(), at.add(16), REST.len());
                at
            };
            // First, where `take` calls from, through a stub of its own.
            let probe = new_function();
            let mut ring = vec![0u64; 1 + KEPT];
            let keep = 0u8;
            let code = token_stub(
                ring.as_mut_ptr() as usize,
                &keep as *const u8 as usize,
                [1, 2],
                lock,
                probe as usize + 16,
            );
            std::ptr::copy_nonoverlapping(code.as_ptr(), probe.add(0x400), code.len());
            let f = std::mem::transmute::<*mut u8, extern "system" fn(u8) -> u64>(probe.add(0x400));
            assert_eq!(take(f, 1), lock as u64 + 1);
            let from = (ring[1] & mask) as usize;
            kernel::free(probe);

            for old in [true, false] {
                let at = new_function();
                let (fun, back, refused) = (at as usize, at as usize + 16, [3, from]);
                let f = std::mem::transmute::<*mut u8, extern "system" fn(u8) -> u64>(at);
                let (first, put) =
                    hook(&read_own, fun, &TOKEN_EXPECT, refused, lock, back).unwrap();
                assert!(put, "put in by the first copy");
                refuse(first, old);
                let (page, put) = hook(&read_own, fun, &TOKEN_EXPECT, refused, lock, back).unwrap();
                assert_eq!(
                    (page, put),
                    (first, false),
                    "the same hook and page, left {old}"
                );
                refuse(page, !old);
                let want = if old { lock as u64 + 1 } else { 0 };
                assert_eq!(
                    take(f, 1),
                    want,
                    "the new copy's answer ({}), not the old",
                    !old
                );
                NOTES.store(page, Ordering::Release);
                stop();
                assert_eq!(NOTES.load(Ordering::Acquire), 0);
                assert_eq!(take(f, 1), lock as u64 + 1, "after unloading: a token");
                assert_eq!(noted(page), 2);
            }
        }
    }

    /// A hook that isn't this one is left alone, and not taken as in.
    #[test]
    fn another_hook_is_not_taken_for_this_one() {
        // SAFETY: memory of our own, starting with a jump elsewhere.
        unsafe {
            let at = executable();
            assert!(!at.is_null());
            let other = jump(at as usize + 0x800);
            std::ptr::copy_nonoverlapping(other.as_ptr(), at, other.len());
            let got = hook(
                &read_own,
                at as usize,
                &TOKEN_EXPECT,
                [3, 4],
                0x7000_0000,
                at as usize + 16,
            );
            assert!(got.is_err(), "{got:?}");
            assert_eq!(std::slice::from_raw_parts(at, 14), other, "left as it was");
            kernel::free(at);
        }
    }
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod slow_hooks {
    use super::super::slow_time::*;
    use super::PAGE;
    use crate::guards::kernel;

    /// Executable memory of our own for a test's code.
    fn executable() -> *mut u8 {
        kernel::allocate(PAGE, kernel::EXECUTE_READWRITE)
    }

    /// Runs `hook` (made to go back to the `ret` it is given) as the title
    /// would: `xmm0`, `xmm1` and `rsi` set, and the zero flag set or not
    /// before it. Whether the zero flag was set after, and `xmm0` after.
    fn run(
        hook: impl Fn(usize) -> Vec<u8>,
        xmm0: f32,
        xmm1: f32,
        rsi: usize,
        zero: bool,
    ) -> (bool, f32) {
        run_reading(hook, xmm0, xmm1, rsi, zero, 0)
    }

    /// The same, with register `xmm` read back instead of `xmm0`.
    fn run_reading(
        hook: impl Fn(usize) -> Vec<u8>,
        xmm0: f32,
        xmm1: f32,
        rsi: usize,
        zero: bool,
        xmm: u8,
    ) -> (bool, f32) {
        // SAFETY: executable memory of our own for the hook, a `ret` it goes
        // back to, and a caller that sets rsi and the zero flag around it.
        unsafe {
            let code = executable();
            assert!(!code.is_null());
            let base = code as usize;
            *code.add(0x800) = 0xC3; // ret
            // Where the opening menu skips to: vmovaps xmm0, xmm1; ret
            let skip = [0xC5u8, 0xF8, 0x28, 0xC1, 0xC3];
            std::ptr::copy_nonoverlapping(skip.as_ptr(), code.add(0x800 + SKIP), skip.len());
            let hook = hook(base + 0x800);
            assert!(hook.len() < 0x700);
            std::ptr::copy_nonoverlapping(hook.as_ptr(), code.add(0x100), hook.len());
            // push rsi; mov rsi, r8; cmp r9, 0; mov rax, hook; call rax;
            // setz al; movzx eax, al; vmovd ecx, xmm; shl rcx, 32;
            // or rax, rcx; pop rsi; ret
            let mut caller = vec![0x56, 0x4C, 0x89, 0xC6, 0x49, 0x83, 0xF9, 0x00, 0x48, 0xB8];
            caller.extend_from_slice(&((base + 0x100) as u64).to_le_bytes());
            caller.extend_from_slice(&[
                0xFF,
                0xD0,
                0x0F,
                0x94,
                0xC0,
                0x0F,
                0xB6,
                0xC0,
                0xC5,
                0xF9,
                0x7E,
                0xC1 | xmm << 3,
                0x48,
                0xC1,
                0xE1,
                0x20,
                0x48,
                0x09,
                0xC8,
                0x5E,
                0xC3,
            ]);
            std::ptr::copy_nonoverlapping(caller.as_ptr(), code, caller.len());
            let call = std::mem::transmute::<
                *mut u8,
                extern "system" fn(f32, f32, usize, usize) -> u64,
            >(code);
            let after = call(xmm0, xmm1, rsi, usize::from(!zero));
            kernel::free(code);
            (after & 1 != 0, f32::from_bits((after >> 32) as u32))
        }
    }

    /// From where `run` has a hook go back to, to where one skips to.
    const SKIP: usize = 0x10;

    fn page() -> Vec<u8> {
        let mut page = vec![0u8; 4096];
        page[ONE..ONE + 4].copy_from_slice(&1.0f32.to_le_bytes());
        page
    }

    /// The menu opening: what it wrote, the zero flag after, for the title's
    /// flag `fastest`, and whether it skipped working out the slowest speed.
    fn open(page: &mut [u8], fastest: u32) -> (f32, bool, bool) {
        let mut speed = 0.5f32;
        let p = page.as_mut_ptr() as usize;
        let s = &mut speed as *mut f32 as usize;
        let f = &fastest as *const u32 as usize;
        // xmm0 is 0.0 unless it skipped, which makes it xmm1's 1.0.
        let (zero, xmm0) = run(
            |back| opens(p, s, f, back, back + SKIP),
            0.0,
            1.0,
            0,
            fastest != 0,
        );
        (speed, zero, xmm0 == 1.0)
    }

    /// The easing from `from` towards `to`, `along` of the way: what it
    /// stored, and whether the zero flag set before it was still set after.
    fn ease(page: &mut [u8], from: f32, to: f32, along: f32, zero: bool) -> (f32, bool) {
        let object = [0.0f32, from, 0.0, 0.0];
        let mut stored = f32::NAN;
        let p = page.as_mut_ptr() as usize;
        let s = &mut stored as *mut f32 as usize;
        let (zero, _) = run(
            |back| eases(p, s, back),
            along,
            to,
            object.as_ptr() as usize,
            zero,
        );
        (stored, zero)
    }

    /// A script asking for `value`: what was stored, what the title goes on
    /// with in `xmm0`, and the zero flag after, for the title's flag
    /// `fastest`.
    fn script(page: &mut [u8], value: f32, fastest: u32) -> (f32, f32, bool) {
        let mut stored = f32::NAN;
        let p = page.as_mut_ptr() as usize;
        let s = &mut stored as *mut f32 as usize;
        let f = &fastest as *const u32 as usize;
        let (zero, xmm0) = run(|back| from_xmm0(p, s, f, back), value, 0.0, 0, fastest != 0);
        (stored, xmm0, zero)
    }

    #[test]
    fn scripts_keep_time_at_full_speed_only_when_asked() {
        let mut page = page();
        // Offline: as the script asked, and the title's compare.
        assert_eq!(script(&mut page, 0.1, 0), (0.1, 0.1, true));
        assert_eq!(script(&mut page, 0.1, 1), (0.1, 0.1, false));
        assert_eq!(page[KEPT_OFF], 0);
        page[KEEP] = 1;
        // Online: 1.0, stored and gone on with, counted, the same compare.
        assert_eq!(script(&mut page, 0.1, 0), (1.0, 1.0, true));
        assert_eq!(script(&mut page, 0.0, 3), (1.0, 1.0, false));
        assert_eq!(page[KEPT_OFF], 2);
        // Full speed or faster: as asked, not counted.
        assert_eq!(script(&mut page, 1.0, 0), (1.0, 1.0, true));
        assert_eq!(script(&mut page, 2.0, 0), (2.0, 2.0, true));
        assert_eq!(page[KEPT_OFF], 2);
    }

    /// The camera asking for `value`: what was stored, what the title goes
    /// on with in `xmm2`, and the zero flag after, for the title's flag
    /// `fastest`.
    fn slow_camera(page: &mut [u8], value: f32, fastest: u32) -> (f32, f32, bool) {
        let mut object = [0.0f32; 24];
        object[0x5C / 4] = value;
        let mut stored = f32::NAN;
        let p = page.as_mut_ptr() as usize;
        let s = &mut stored as *mut f32 as usize;
        let f = &fastest as *const u32 as usize;
        let o = object.as_ptr() as usize;
        let (zero, xmm2) = run_reading(|back| camera(p, s, f, back), 0.0, 0.0, o, fastest != 0, 2);
        (stored, xmm2, zero)
    }

    #[test]
    fn the_camera_keeps_time_at_full_speed_only_when_asked() {
        let mut page = page();
        // Offline: as the camera asked, and the title's compare.
        assert_eq!(slow_camera(&mut page, 0.25, 0), (0.25, 0.25, true));
        assert_eq!(slow_camera(&mut page, 0.25, 1), (0.25, 0.25, false));
        assert_eq!(page[KEPT_OFF], 0);
        page[KEEP] = 1;
        // Online: 1.0, stored and gone on with, counted, the same compare.
        assert_eq!(slow_camera(&mut page, 0.25, 0), (1.0, 1.0, true));
        assert_eq!(slow_camera(&mut page, 0.0, 5), (1.0, 1.0, false));
        assert_eq!(page[KEPT_OFF], 2);
        // Full speed: as asked, not counted.
        assert_eq!(slow_camera(&mut page, 1.0, 0), (1.0, 1.0, true));
        assert_eq!(page[KEPT_OFF], 2);
    }

    #[test]
    fn opening_the_menu_keeps_time_at_full_speed_only_when_asked() {
        let mut page = page();
        // Offline: 0.1, as the title writes it, and the title's compare.
        assert_eq!(open(&mut page, 0), (0.1, true, false));
        assert_eq!(open(&mut page, 1), (0.1, false, false));
        assert_eq!(page[KEPT_OFF], 0);
        page[KEEP] = 1;
        // Online: 1.0, counted, and past the title's own 0.1.
        let (speed, _, skipped) = open(&mut page, 0);
        assert_eq!((speed, skipped), (1.0, true));
        let (speed, _, skipped) = open(&mut page, 7);
        assert_eq!((speed, skipped), (1.0, true));
        assert_eq!(page[KEPT_OFF], 2);
    }

    #[test]
    fn the_easing_keeps_time_at_full_speed_only_when_asked() {
        let mut page = page();
        // Offline: halfway from 1.0 to 0.1, as the title works it out.
        assert_eq!(ease(&mut page, 1.0, 0.1, 0.5, true), (0.55, true));
        assert_eq!(page[KEPT_OFF], 0);
        page[KEEP] = 1;
        // Online: kept at 1.0, and counted.
        assert_eq!(ease(&mut page, 1.0, 0.1, 0.5, true), (1.0, true));
        assert_eq!(ease(&mut page, 0.1, 0.1, 1.0, false), (1.0, false));
        assert_eq!(page[KEPT_OFF], 2);
        // Full speed already: stored as it is, not counted.
        assert_eq!(ease(&mut page, 1.0, 1.0, 1.0, false), (1.0, false));
        assert_eq!(page[KEPT_OFF], 2);
    }
}
