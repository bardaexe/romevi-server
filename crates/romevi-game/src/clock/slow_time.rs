// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 8bb87d7:
// `mods/sixm/src/slow_time.rs`. Changed by the ROME VI contributors, 2026: the title is the
// image ROME VI attached and its code is read with that image's read; when to keep time at full
// speed is the framework's (`romevi-client`) to say, and it logs the holds; the console
// command is left out.

//! On a server, the game's menus, scripts, focus and the camera no longer slow time: holding
//! down on the D-pad (the quick menu for the cinematic view, markers and
//! the camera), right on the D-pad, any script's `SET_TIME_SCALE` below
//! 1.0, the focus ability (L3 and R3), which otherwise still works, and the
//! camera's slow motion, as when you die (Wasted). Offline and in Story
//! Mode they slow it as before.
//!
//! The title keeps seven speeds at title+0x6DD88F0, one for each system
//! that can slow time, and runs at the slowest of them (kept at
//! title+0x6DF5B80, worked out again wherever one is set). Traced
//! 2026-12-14 by holding each menu open: down on the D-pad moved only the
//! third speed (title+0x6DD88F8), right on the D-pad only the second
//! (title+0x6DD88F4), each to 0.1 while open and back to 1.0.
//!
//! The down menu's code (title+0x2259160) sets the third speed two ways:
//! - as it opens, it writes 0.1 straight in (title+0x22592D5), and works
//!   out the slowest speed with a 0.1 of its own (title+0x5FC7020), not
//!   with the one it wrote;
//! - its easing (title+0x1F68ED0) moves it from where it was (+4 in its
//!   caller's object) towards 0.1 or 1.0 (the pair at title+0x615A1E0)
//!   and stores it (title+0x1F68F75).
//!
//! The second speed is the scripts': `SET_TIME_SCALE` (title+0x3E91720)
//! hands its value to title+0x3E957B0, which stores it (title+0x3E957C2)
//! and works out the slowest speed from it. Its only other caller asks for
//! 1.0. A resource's call below 1.0 is refused before it reaches the game (`romevi_natives::LIMITS`).
//!
//! Focus eases the fourth speed (title+0x6DD88FC) towards what the ability
//! asks for (title+0xC4A7F0) and stores it (title+0xC4A8DC); the ability's
//! own timing is kept apart from the speed (+50h to +58h in its object).
//!
//! The camera's slow motion, as when you die, sets the first speed
//! (title+0x6DD88F0) from what it asks for (+5Ch in its object), in
//! title+0xF51CB0 (title+0xF52134).
//!
//! All five stores are hooked. While on a server, each stores 1.0 where it
//! would have slowed time, and the slowest speed is worked out from that,
//! as before. Only the menu's opening skips that step, as the title itself
//! does when it doesn't slow time there: its own 0.1 would win. A script
//! can still ask for time to run faster. The other two
//! speeds, and these offline, are left alone.
//!
//! The framework can be replaced while the game runs. The
//! hooks stay and keep reading the page the copy before made, so a new copy
//! finds that page in them and goes on with it; a copy unloading clears its
//! answer, so the menu slows time again if none comes back.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use crate::guards::code::{JUMP_LEN, jump, jump_from, jump_target, land};
use crate::guards::patch::Read;
use crate::guards::place::{self, code};

/// As the menu opens: `mov dword [title+0x6DD88F8], 0.1`, then `cmp dword
/// [title+0xAB778B0], 0`, whose flags the title reads after. Nothing jumps
/// into these 17 bytes.
pub(super) const OPENS_AT: usize = 0x225_92D5;
pub(super) const OPENS_EXPECT: [u8; 17] = [
    0xC7, 0x05, 0x19, 0xF6, 0xB7, 0x04, 0xCD, 0xCC, 0xCC, 0x3D, 0x83, 0x3D, 0xCA, 0xE5, 0x91, 0x08,
    0x00,
];
/// Where the title goes on when the menu opens without slowing time (the
/// `jnz` right before [`OPENS_AT`] goes here too): past the 0.1 and past
/// working out the slowest speed, which would use 0.1 whatever is stored.
pub(super) const OPENS_SKIP: usize = 0x225_94AC;
/// The flag that `cmp` reads: whether the slowest or the fastest speed wins.
pub(super) const FASTEST_WINS: usize = 0xAB7_78B0;
/// The easing's last steps: `vmovss xmm2,[rsi+4]; vsubss xmm1,xmm1,xmm2;
/// vfmadd213ss xmm1,xmm0,xmm2` (the eased speed, into `xmm1`), then `vmovss
/// [title+0x6DD88F8],xmm1`. The flags of a `cmp` before them are read after
/// them; nothing jumps into these 22 bytes.
pub(super) const EASES_AT: usize = 0x1F6_8F75;
pub(super) const EASES_EXPECT: [u8; 22] = [
    0xC5, 0xFA, 0x10, 0x56, 0x04, 0xC5, 0xF2, 0x5C, 0xCA, 0xC4, 0xE2, 0x79, 0xA9, 0xCA, 0xC5, 0xFA,
    0x11, 0x0D, 0x6D, 0xF9, 0xE6, 0x04,
];
/// The speed the menu sets.
pub(super) const SPEED: usize = 0x6DD_88F8;
/// `SET_TIME_SCALE`'s setter: `vmovss [title+0x6DD88F4], xmm0` (the
/// script's value), then `cmp dword [title+0xAB778B0], 0`, whose flags the
/// title reads after; it works out the slowest speed from `xmm0`. Nothing
/// jumps into these 15 bytes.
pub(super) const SCRIPTS_AT: usize = 0x3E9_57C2;
pub(super) const SCRIPTS_EXPECT: [u8; 15] = [
    0xC5, 0xFA, 0x11, 0x05, 0x2A, 0x31, 0xF4, 0x02, 0x83, 0x3D, 0xDF, 0x20, 0xCE, 0x06, 0x00,
];
/// The speed scripts set.
pub(super) const SCRIPT_SPEED: usize = 0x6DD_88F4;
/// Focus's easing: `vmovss [title+0x6DD88FC], xmm0` (the eased speed), then
/// `cmp dword [title+0xAB778B0], 0`, as in `SET_TIME_SCALE`'s setter. The
/// title jumps to the first; nothing jumps into the rest of these 15 bytes.
pub(super) const FOCUS_AT: usize = 0x0C4_A8DC;
pub(super) const FOCUS_EXPECT: [u8; 15] = [
    0xC5, 0xFA, 0x11, 0x05, 0x18, 0xE0, 0x18, 0x06, 0x83, 0x3D, 0xC5, 0xCF, 0xF2, 0x09, 0x00,
];
/// The speed focus sets.
pub(super) const FOCUS_SPEED: usize = 0x6DD_88FC;
/// The camera's slow motion, as when you die (Wasted): `vmovss xmm2,
/// [rsi+5Ch]` (the speed it asks for), `cmp dword [title+0xAB778B0], 0`,
/// then `vmovss [title+0x6DD88F0], xmm2`; the title works out the slowest
/// speed from `xmm2`, with the compare's flags. The title jumps to the
/// first; nothing jumps into the rest of these 20 bytes.
pub(super) const CAMERA_AT: usize = 0x0F5_2134;
pub(super) const CAMERA_EXPECT: [u8; 20] = [
    0xC5, 0xFA, 0x10, 0x56, 0x5C, 0x83, 0x3D, 0x70, 0x57, 0xC2, 0x09, 0x00, 0xC5, 0xFA, 0x11, 0x15,
    0xA8, 0x67, 0xE8, 0x05,
];
/// The speed the camera sets.
pub(super) const CAMERA_SPEED: usize = 0x6DD_88F0;
/// The speeds the menu writes as it opens, and otherwise.
pub(super) const SLOW: u32 = 0x3DCC_CCCD;
pub(super) const FULL: u32 = 0x3F80_0000;

/// In the hooks' page: times a slower speed was kept off, a 1.0 for the
/// easing's and the scripts' hooks to compare with and store, and the byte that says to keep
/// it off.
pub(super) const KEPT_OFF: usize = 0;
pub(super) const ONE: usize = 0x10;
pub(super) const KEEP: usize = 0x800;

/// The page the hooks count in and read `KEEP` from (0 before they are in).
static PAGE: AtomicUsize = AtomicUsize::new(0);
/// Times kept off as of the last tick, to log each hold once.
static SEEN: AtomicUsize = AtomicUsize::new(0);
/// One kept off after this long without one starts another hold.
pub const APART: Duration = Duration::from_secs(1);

/// Whether a slower speed kept off now starts a hold, `since` the last one.
pub fn starts_a_hold(since: Option<Duration>) -> bool {
    since.is_none_or(|gap| gap >= APART)
}

/// How each hook's code starts: `pushfq; push rcx; mov rcx, page`.
fn head(s: &mut Vec<u8>, page: usize) {
    s.push(0x9C); // pushfq
    s.push(0x51); // push rcx
    s.extend_from_slice(&[0x48, 0xB9]); // mov rcx, page
    s.extend_from_slice(&(page as u64).to_le_bytes());
}

/// `cmp byte [rcx+KEEP], 0; je`: the jump's offset, for `land`.
fn unless_kept(s: &mut Vec<u8>) -> usize {
    s.extend_from_slice(&[0x80, 0xB9]);
    s.extend_from_slice(&(KEEP as u32).to_le_bytes());
    s.push(0x00);
    jump_from(s, 0x74)
}

/// The hook as the menu opens. If the byte at `page + KEEP` is set, it
/// writes 1.0 to `speed`, counts it and goes on at `skip`. Else it writes
/// 0.1 as the title does, makes the title's compare of the dword at `flag`
/// with 0 and goes on at `back`. Every register is kept.
pub(super) fn opens(page: usize, speed: usize, flag: usize, back: usize, skip: usize) -> Vec<u8> {
    let mut s = Vec::new();
    head(&mut s, page);
    let slow = unless_kept(&mut s);
    s.extend_from_slice(&[0xF0, 0xFF, 0x01]); // lock inc dword [rcx+KEPT_OFF]
    store(&mut s, speed, FULL);
    s.extend_from_slice(&jump(skip));
    land(&mut s, slow); // slow:
    store(&mut s, speed, SLOW);
    compare(&mut s, flag);
    s.extend_from_slice(&jump(back));
    s
}

/// `mov dword [speed], value` by way of `rcx`, then what `head` pushed back.
fn store(s: &mut Vec<u8>, speed: usize, value: u32) {
    s.extend_from_slice(&[0x48, 0xB9]); // mov rcx, speed
    s.extend_from_slice(&(speed as u64).to_le_bytes());
    s.extend_from_slice(&[0xC7, 0x01]); // mov dword [rcx], value
    s.extend_from_slice(&value.to_le_bytes());
    s.push(0x59); // pop rcx
    s.push(0x9D); // popfq
}

/// The title's `cmp dword [flag], 0`, keeping `rax`.
fn compare(s: &mut Vec<u8>, flag: usize) {
    s.push(0x50); // push rax
    s.extend_from_slice(&[0x48, 0xB8]); // mov rax, flag
    s.extend_from_slice(&(flag as u64).to_le_bytes());
    s.extend_from_slice(&[0x83, 0x38, 0x00]); // cmp dword [rax], 0
    s.push(0x58); // pop rax
}

/// The hook on the camera's slow motion. It loads the speed the camera asks
/// for from `rsi + 5Ch` into `xmm2`, as the title does; if the byte at
/// `page + KEEP` is set and it is below 1.0, makes it 1.0 and counts it;
/// then stores it at `speed`, makes the title's compare of the dword at
/// `flag` with 0 and goes on at `back` with it in `xmm2`. Every other
/// register is kept.
pub(super) fn camera(page: usize, speed: usize, flag: usize, back: usize) -> Vec<u8> {
    let mut s = Vec::new();
    head(&mut s, page);
    s.extend_from_slice(&CAMERA_EXPECT[..5]); // vmovss xmm2, [rsi+5Ch]
    let off = unless_kept(&mut s);
    s.extend_from_slice(&[0xC5, 0xF8, 0x2E, 0x51, ONE as u8]); // vucomiss xmm2, [rcx+ONE]
    let full = jump_from(&mut s, 0x73); // jae store: not slower
    s.extend_from_slice(&[0xC5, 0xFA, 0x10, 0x51, ONE as u8]); // vmovss xmm2, [rcx+ONE]
    s.extend_from_slice(&[0xF0, 0xFF, 0x01]); // lock inc dword [rcx+KEPT_OFF]
    land(&mut s, off); // store:
    land(&mut s, full);
    s.extend_from_slice(&[0x48, 0xB9]); // mov rcx, speed
    s.extend_from_slice(&(speed as u64).to_le_bytes());
    s.extend_from_slice(&[0xC5, 0xFA, 0x11, 0x11]); // vmovss [rcx], xmm2
    s.push(0x59); // pop rcx
    s.push(0x9D); // popfq
    compare(&mut s, flag);
    s.extend_from_slice(&jump(back));
    s
}

/// The hook where a speed is stored from `xmm0` (scripts' `SET_TIME_SCALE`,
/// focus). If the byte at `page + KEEP` is set and `xmm0` is below 1.0,
/// makes it 1.0 and counts it; then stores it at `speed`, makes the title's compare of the dword at
/// `flag` with 0 and goes on at `back` with it in `xmm0`. Every other
/// register is kept.
pub(super) fn from_xmm0(page: usize, speed: usize, flag: usize, back: usize) -> Vec<u8> {
    let mut s = Vec::new();
    head(&mut s, page);
    let off = unless_kept(&mut s);
    s.extend_from_slice(&[0xC5, 0xF8, 0x2E, 0x41, ONE as u8]); // vucomiss xmm0, [rcx+ONE]
    let full = jump_from(&mut s, 0x73); // jae store: not slower
    s.extend_from_slice(&[0xC5, 0xFA, 0x10, 0x41, ONE as u8]); // vmovss xmm0, [rcx+ONE]
    s.extend_from_slice(&[0xF0, 0xFF, 0x01]); // lock inc dword [rcx+KEPT_OFF]
    land(&mut s, off); // store:
    land(&mut s, full);
    s.extend_from_slice(&[0x48, 0xB9]); // mov rcx, speed
    s.extend_from_slice(&(speed as u64).to_le_bytes());
    s.extend_from_slice(&[0xC5, 0xFA, 0x11, 0x01]); // vmovss [rcx], xmm0
    s.push(0x59); // pop rcx
    s.push(0x9D); // popfq
    compare(&mut s, flag);
    s.extend_from_slice(&jump(back));
    s
}

/// The hook on the easing. It works out the eased speed as the title does,
/// and if the byte at `page + KEEP` is set and the speed is below 1.0,
/// makes it 1.0 and counts it; then stores it at `speed` and goes on at
/// `back`. The title reads the flags of a compare made before these steps
/// after them, so they are kept, and so are `rax` and `rcx`.
pub(super) fn eases(page: usize, speed: usize, back: usize) -> Vec<u8> {
    let mut s = Vec::new();
    head(&mut s, page);
    s.extend_from_slice(&EASES_EXPECT[..14]); // the easing, as the title has it
    let off = unless_kept(&mut s);
    s.extend_from_slice(&[0xC5, 0xF8, 0x2E, 0x49, ONE as u8]); // vucomiss xmm1, [rcx+ONE]
    let full = jump_from(&mut s, 0x73); // jae store: not slower
    s.extend_from_slice(&[0xC5, 0xFA, 0x10, 0x49, ONE as u8]); // vmovss xmm1, [rcx+ONE]
    s.extend_from_slice(&[0xF0, 0xFF, 0x01]); // lock inc dword [rcx+KEPT_OFF]
    land(&mut s, off); // store:
    land(&mut s, full);
    s.extend_from_slice(&[0x48, 0xB9]); // mov rcx, speed
    s.extend_from_slice(&(speed as u64).to_le_bytes());
    s.extend_from_slice(&[0xC5, 0xFA, 0x11, 0x09]); // vmovss [rcx], xmm1
    s.push(0x59); // pop rcx
    s.push(0x9D); // popfq
    s.extend_from_slice(&jump(back));
    s
}

/// One place hooked: where, the bytes it replaces, and its code for a page.
pub(super) struct Site {
    pub(super) name: &'static str,
    pub(super) at: usize,
    pub(super) expect: &'static [u8],
    pub(super) code: Box<dyn Fn(usize) -> Vec<u8>>,
}

pub(super) fn sites(base: usize) -> [Site; 5] {
    let speed = base + SPEED;
    let opens_at = base + OPENS_AT;
    let eases_at = base + EASES_AT;
    let scripts_at = base + SCRIPTS_AT;
    let script_speed = base + SCRIPT_SPEED;
    let focus_at = base + FOCUS_AT;
    let focus_speed = base + FOCUS_SPEED;
    let camera_at = base + CAMERA_AT;
    let camera_speed = base + CAMERA_SPEED;
    let flag = base + FASTEST_WINS;
    [
        Site {
            name: "as the menu opens",
            at: opens_at,
            expect: &OPENS_EXPECT,
            code: Box::new(move |page| {
                let back = opens_at + OPENS_EXPECT.len();
                opens(page, speed, flag, back, base + OPENS_SKIP)
            }),
        },
        Site {
            name: "the menu's easing",
            at: eases_at,
            expect: &EASES_EXPECT,
            code: Box::new(move |page| eases(page, speed, eases_at + EASES_EXPECT.len())),
        },
        Site {
            name: "scripts' SET_TIME_SCALE",
            at: scripts_at,
            expect: &SCRIPTS_EXPECT,
            code: Box::new(move |page| {
                from_xmm0(page, script_speed, flag, scripts_at + SCRIPTS_EXPECT.len())
            }),
        },
        Site {
            name: "focus",
            at: focus_at,
            expect: &FOCUS_EXPECT,
            code: Box::new(move |page| {
                from_xmm0(page, focus_speed, flag, focus_at + FOCUS_EXPECT.len())
            }),
        },
        Site {
            name: "the camera's slow motion (Wasted)",
            at: camera_at,
            expect: &CAMERA_EXPECT,
            code: Box::new(move |page| {
                camera(page, camera_speed, flag, camera_at + CAMERA_EXPECT.len())
            }),
        },
    ]
}

/// The page of the hook at `site`, if it is this one: a jump to code that
/// is the code made for that page. After a reload it is the copy before's.
fn ours(read: Read<'_>, site: &Site) -> Option<usize> {
    let to = jump_target(&code(read, site.at, JUMP_LEN))?;
    let head = code(read, to, HEAD_LEN);
    if head.len() != HEAD_LEN || head[..HEAD_OPCODES.len()] != HEAD_OPCODES {
        return None;
    }
    let page = u64::from_le_bytes(head[HEAD_OPCODES.len()..].try_into().ok()?) as usize;
    let want = (site.code)(page);
    (code(read, to, want.len()) == want && code(read, page, PAGE_SIZE).len() == PAGE_SIZE)
        .then_some(page)
}

/// How each hook's code starts (`pushfq; push rcx; mov rcx,`), before the page's address.
const HEAD_OPCODES: [u8; 4] = [0x9C, 0x51, 0x48, 0xB9];
/// Those, and the page's 8-byte address.
const HEAD_LEN: usize = HEAD_OPCODES.len() + 8;
/// The hooks' page: one page of memory of its own.
const PAGE_SIZE: usize = 4096;

/// Puts the hook in at `site` reading `page`, unless it is in already: whether
/// it was put in now, or why it is not in.
fn hook(read: Read<'_>, site: &Site, page: usize) -> Result<bool, String> {
    match ours(read, site) {
        Some(found) if found == page => return Ok(false),
        Some(_) => return Err("a hook reading another page is in there".into()),
        None => {}
    }
    if jump_target(&code(read, site.at, JUMP_LEN)).is_some() {
        return Err("another hook is in there".into());
    }
    let put = place::install(
        read,
        site.at,
        site.expect,
        site.expect.len(),
        &(site.code)(page),
    );
    // Only a hook that reads this page counts as in.
    match ours(read, site) {
        Some(found) if found == page => Ok(true),
        _ => Err(put.to_string()),
    }
}

/// A new page for the hooks: their count, their 1.0 and their byte.
fn new_page() -> Option<usize> {
    let page = super::os::page();
    if page == 0 {
        return None;
    }
    // SAFETY: the page is ours, new and writable.
    unsafe { std::ptr::write_volatile((page + ONE) as *mut f32, 1.0) };
    Some(page)
}

/// Puts the hooks in, once, in the title at `base`: for each, by name, whether it was put in
/// now (or found from before a reload), or why it is not in.
pub(super) fn start(read: Read<'_>, base: usize) -> Vec<(&'static str, Result<bool, String>)> {
    let sites = sites(base);
    let found = sites.iter().find_map(|site| ours(read, site));
    let Some(page) = found.or_else(new_page) else {
        return vec![("slow time", Err("no memory for the hooks".into()))];
    };
    let done: Vec<_> = sites
        .iter()
        .map(|site| (site.name, hook(read, site, page)))
        .collect();
    if done.iter().any(|(_, hooked)| hooked.is_ok()) {
        SEEN.store(kept_off(page), Ordering::Relaxed);
        PAGE.store(page, Ordering::Release);
    }
    // A page no hook reads is kept all the same: a failed readback cannot prove a stub was
    // never published.
    done
}

/// On unload: menus, scripts, focus and the camera slow time again, unless a new copy says
/// otherwise.
pub(super) fn stop() {
    let page = PAGE.swap(0, Ordering::AcqRel);
    if page != 0 {
        keep(page, false);
    }
}

/// Whether any hook is in.
pub(super) fn active() -> bool {
    PAGE.load(Ordering::Acquire) != 0
}

/// Says whether the hooks keep the speed at 1.0.
pub(super) fn keep_full_speed(on: bool) {
    let page = PAGE.load(Ordering::Acquire);
    if page != 0 {
        keep(page, on);
    }
}

/// Sets whether the hooks keep the speed at 1.0.
fn keep(page: usize, on: bool) {
    // SAFETY: a byte of the hooks' page, which stays; they only read it.
    unsafe { std::ptr::write_volatile((page + KEEP) as *mut u8, on as u8) };
}

/// The times the hooks kept a slower speed off.
fn kept_off(page: usize) -> usize {
    // SAFETY: the hooks' page, which stays.
    unsafe { std::ptr::read_volatile((page + KEPT_OFF) as *const u32) as usize }
}

/// Whether the hooks kept a slower speed off since the last time this was asked.
pub(super) fn kept_off_since() -> bool {
    let page = PAGE.load(Ordering::Acquire);
    if page == 0 {
        return false;
    }
    let now = kept_off(page);
    SEEN.swap(now, Ordering::Relaxed) != now
}
