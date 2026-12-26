// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Small hooks in the title's code, for when no runtime does them for the framework (the
//! self-hosted mode, `docs/design/ROMEVI-MOD.md`): a `call rel32` redirected to a thunk
//! (call-site redirect), a call replaced by a function of the same ABI, a function entry turned
//! into a jump to a thunk (entry hook), and a one-shot detour that undoes itself the first time
//! it runs.
//!
//! Ported from larp's `crates/larp-loader/src/callhook.rs` as VODKA carries it (VODKA by skuza,
//! a fork of larp; GPL-3.0-or-later, as ROME VI), with the same thunks byte for byte: the
//! runtime's `hook`, `redirect` and `replace` and these behave the same for the framework.
//!
//! Generated code goes on a page of ours within `rel32` reach of the patched code; the title's
//! bytes are rewritten only after checking them. The thunk saves every volatile register, the
//! flags and xmm0-5, calls a routine of ours with a pointer to the saved general registers
//! ([`Regs`]), restores everything, runs the bytes it replaced (an entry hook's prologue; nothing
//! for a call site) and jumps on to the original code: the title sees the same registers, flags
//! and stack as without it. The routine runs on a 16-byte aligned stack with its shadow space.
//!
//! A function entry that a runtime may have hooked already is chained ([`chain_entry`],
//! [`chain_detour`]): the entry holds either the title's own first bytes, or a jump the runtime
//! wrote (`E9 rel32`, or `FF 25 00000000` and an address). The framework then runs first and goes
//! on where that jump went; any other bytes are refused and left as they are.
//!
//! "No thread runs yet" in the promises below is the start's. A join from single player places the same
//! patches in the running game: then the bytes are written with every other thread stopped and none of
//! them inside or on its way back into them ([`crate::guards::live`]).

pub use romevi_abi::{Before, Regs};

/// Why a patch was refused. Nothing was changed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("the bytes at {at:#x} are {found:02x?}, not what was expected")]
    Bytes { at: usize, found: Vec<u8> },
    #[error("a prologue of {0} bytes has no room for a jump")]
    Short(usize),
    #[error("no free page within rel32 reach of {0:#x}")]
    NoPage(usize),
    #[error("the thunk is out of rel32 reach")]
    Reach,
    #[error("the code's protection could not be changed")]
    Protect,
    #[error("the code could not be changed in the running game: {0}")]
    Running(&'static str),
    #[error("hooks need Windows on x86-64")]
    Unsupported,
}

/// Whether `code` (5 bytes at address `site`) is `call target`.
pub fn is_call_to(code: &[u8], site: usize, target: usize) -> bool {
    code.len() >= 5
        && code[0] == 0xE8
        && (site as i64 + 5 + i64::from(i32::from_le_bytes([code[1], code[2], code[3], code[4]])))
            as usize
            == target
}

/// The thunk: saves, calls `before`, restores, runs `replaced`, jumps to `resume`. Position
/// independent.
pub fn before_thunk(before: usize, replaced: &[u8], resume: usize) -> Vec<u8> {
    let mut c = vec![
        0x9C, 0x50, 0x51, 0x52, 0x41, 0x50, 0x41, 0x51, 0x41, 0x52, 0x41, 0x53,
    ];
    c.extend([0x48, 0x81, 0xEC, 0x88, 0, 0, 0]); // sub rsp, 0x88
    for x in 0..6u8 {
        c.extend([0xF3, 0x0F, 0x7F, 0x44 | (x << 3), 0x24, 0x20 + 0x10 * x]); // movdqu [rsp+..], xmmN
    }
    c.extend([0x48, 0x8D, 0x8C, 0x24, 0x88, 0, 0, 0]); // lea rcx, [rsp+0x88]: the saved registers
    c.extend([0x48, 0xB8]);
    c.extend((before as u64).to_le_bytes()); // mov rax, before
    c.extend([0xFF, 0xD0]); // call rax
    for x in 0..6u8 {
        c.extend([0xF3, 0x0F, 0x6F, 0x44 | (x << 3), 0x24, 0x20 + 0x10 * x]); // movdqu xmmN, [rsp+..]
    }
    c.extend([0x48, 0x81, 0xC4, 0x88, 0, 0, 0]); // add rsp, 0x88
    c.extend([
        0x41, 0x5B, 0x41, 0x5A, 0x41, 0x59, 0x41, 0x58, 0x5A, 0x59, 0x58, 0x9D,
    ]);
    c.extend(replaced);
    c.extend([0xFF, 0x25, 0, 0, 0, 0]); // jmp [rip]
    c.extend((resume as u64).to_le_bytes());
    c
}

/// The offset of a `rel32` from the end of an instruction at `from_end` to `to`.
pub fn rel32(from_end: usize, to: usize) -> Result<[u8; 4], Error> {
    i32::try_from(to as i64 - from_end as i64)
        .map(i32::to_le_bytes)
        .map_err(|_| Error::Reach)
}

#[cfg(all(windows, target_arch = "x86_64"))]
mod os {
    use super::Error;
    use std::ffi::c_void;

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_RESERVE: u32 = 0x2000;
    const PAGE_READWRITE: u32 = 0x04;
    const PAGE_EXECUTE_READ: u32 = 0x20;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualAlloc(at: *mut c_void, size: usize, kind: u32, protect: u32) -> *mut c_void;
        fn VirtualProtect(at: *const c_void, size: usize, protect: u32, old: *mut u32) -> i32;
        fn FlushInstructionCache(process: *mut c_void, at: *const c_void, size: usize) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
    }

    /// A fresh, writable, zeroed page within `rel32` reach of `base` (searched 1 GiB each
    /// side). Kept for the rest of the process.
    pub fn near(base: usize) -> Result<*mut u8, Error> {
        const GRANULE: usize = 0x1_0000;
        let above = (base + 1).next_multiple_of(GRANULE);
        for k in 0..(1usize << 14) {
            for hint in [
                base.checked_sub(GRANULE + k * GRANULE)
                    .map(|a| a & !(GRANULE - 1)),
                Some(above + k * GRANULE),
            ] {
                let Some(hint) = hint else { continue };
                // SAFETY: a fresh allocation at a free address, or null.
                let page = unsafe {
                    VirtualAlloc(
                        hint as *mut c_void,
                        4096,
                        MEM_COMMIT | MEM_RESERVE,
                        PAGE_READWRITE,
                    )
                };
                if !page.is_null() {
                    return Ok(page.cast());
                }
            }
        }
        Err(Error::NoPage(base))
    }

    /// `code` on a fresh page near `near_to`, made executable.
    pub fn place(near_to: usize, code: &[u8]) -> Result<usize, Error> {
        assert!(code.len() <= 4096, "a thunk fits a page");
        let page = near(near_to)?;
        // SAFETY: a fresh writable page of ours, 4096 bytes.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page, code.len()) };
        let mut old = 0;
        // SAFETY: our page.
        if unsafe { VirtualProtect(page.cast(), 4096, PAGE_EXECUTE_READ, &mut old) } == 0 {
            return Err(Error::Protect);
        }
        Ok(page as usize)
    }

    /// Write `bytes` over the code at `at`. In the running game with every other thread stopped
    /// ([`crate::guards::live`]).
    ///
    /// # Safety
    /// `at..at + bytes.len()` is mapped code, and `bytes` leaves code there that every thread may run.
    pub unsafe fn write_code(at: usize, bytes: &[u8]) -> Result<(), Error> {
        if crate::guards::live::game_runs() {
            // SAFETY: the caller's promise.
            return unsafe { crate::guards::live::write(at, bytes) }.map_err(Error::Running);
        }
        let mut old = 0;
        // SAFETY: the caller's range.
        if unsafe {
            VirtualProtect(
                at as *const c_void,
                bytes.len(),
                PAGE_EXECUTE_READWRITE,
                &mut old,
            )
        } == 0
        {
            return Err(Error::Protect);
        }
        // SAFETY: writable now; see the caller's promise.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len());
            VirtualProtect(at as *const c_void, bytes.len(), old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), at as *const c_void, bytes.len());
        }
        Ok(())
    }

    /// Make a page of ours executable (tests write functions on one).
    #[cfg(test)]
    pub fn executable(page: usize) {
        let mut old = 0;
        // SAFETY: a page of ours.
        let made =
            unsafe { VirtualProtect(page as *const c_void, 4096, PAGE_EXECUTE_READ, &mut old) };
        assert_ne!(made, 0);
    }

    /// Whether `at` is committed memory the process may run.
    pub fn is_code(at: usize) -> bool {
        #[repr(C)]
        struct Basic {
            base: usize,
            allocation_base: usize,
            allocation_protect: u32,
            partition: u16,
            region_size: usize,
            state: u32,
            protect: u32,
            kind: u32,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn VirtualQuery(at: *const c_void, info: *mut Basic, size: usize) -> usize;
        }
        const EXECUTE_ANY: u32 = 0x10 | 0x20 | 0x40 | 0x80;
        // SAFETY: an all-integer struct, zeroed.
        let mut info: Basic = unsafe { std::mem::zeroed() };
        // SAFETY: a query; `info` is ours and as large as said.
        let got =
            unsafe { VirtualQuery(at as *const c_void, &mut info, std::mem::size_of::<Basic>()) };
        got != 0 && info.state == MEM_COMMIT && info.protect & EXECUTE_ANY != 0
    }

    /// Write one pointer-sized slot (an import or a vtable entry), whatever its protection.
    /// Returns what it held.
    ///
    /// # Safety
    /// `slot` is a mapped, 8-byte aligned pointer slot that nothing else writes now.
    pub unsafe fn write_slot(slot: usize, value: usize) -> Result<usize, Error> {
        let mut old = 0;
        // SAFETY: the caller's slot.
        if unsafe { VirtualProtect(slot as *const c_void, 8, PAGE_READWRITE, &mut old) } == 0 {
            return Err(Error::Protect);
        }
        let slot = slot as *mut usize;
        // SAFETY: writable now, aligned (the caller's promise).
        let was = unsafe { slot.replace(value) };
        // SAFETY: as above.
        unsafe { VirtualProtect(slot as *const c_void, 8, old, &mut old) };
        Ok(was)
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
mod os {
    use super::Error;
    pub fn place(_near_to: usize, _code: &[u8]) -> Result<usize, Error> {
        Err(Error::Unsupported)
    }
    pub unsafe fn write_code(_at: usize, _bytes: &[u8]) -> Result<(), Error> {
        Err(Error::Unsupported)
    }
    pub unsafe fn write_slot(_slot: usize, _value: usize) -> Result<usize, Error> {
        Err(Error::Unsupported)
    }
    pub fn is_code(_at: usize) -> bool {
        false
    }
}

pub use os::{is_code, place};

/// Write one pointer-sized slot (an import or a vtable entry), whatever its page's protection;
/// returns what it held.
///
/// # Safety
/// `slot` is a mapped, 8-byte aligned pointer slot nothing else writes now, and whatever reads
/// it can take `value`.
pub unsafe fn write_slot(slot: usize, value: usize) -> Result<usize, Error> {
    // SAFETY: the caller's promise.
    unsafe { os::write_slot(slot, value) }
}

/// Redirect the `call target` at `site` to a thunk that runs `before`, then `target`. Refuses
/// (and changes nothing) unless the 5 bytes there are that call.
///
/// # Safety
/// `site` is mapped title code that no thread runs yet.
pub unsafe fn redirect_call(site: usize, target: usize, before: Before) -> Result<(), Error> {
    // SAFETY: the caller's mapped code.
    let found = unsafe { std::slice::from_raw_parts(site as *const u8, 5) };
    if !is_call_to(found, site, target) {
        return Err(Error::Bytes {
            at: site,
            found: found.to_vec(),
        });
    }
    let thunk = place(site, &before_thunk(before as usize, &[], target))?;
    let mut call = vec![0xE8];
    call.extend(rel32(site + 5, thunk)?);
    // SAFETY: the caller's promise.
    unsafe { os::write_code(site, &call) }
}

/// Replace a verified direct call with a function of the same ABI: it gets the caller's
/// arguments and returns to the caller.
///
/// # Safety
/// `site` is mapped title code no thread runs yet; `replacement` has the original call's ABI,
/// arguments and result, and stays executable.
pub unsafe fn replace_call(site: usize, target: usize, replacement: usize) -> Result<(), Error> {
    // SAFETY: the caller's mapped code.
    let found = unsafe { std::slice::from_raw_parts(site as *const u8, 5) };
    if !is_call_to(found, site, target) {
        return Err(Error::Bytes {
            at: site,
            found: found.to_vec(),
        });
    }
    let offset = match rel32(site + 5, replacement) {
        Ok(offset) => offset,
        Err(_) => {
            // A tail jump leaves the caller's return address and arguments intact.
            let mut jump = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            jump[6..].copy_from_slice(&(replacement as u64).to_le_bytes());
            rel32(site + 5, place(site, &jump)?)?
        }
    };
    let mut call = [0xE8, 0, 0, 0, 0];
    call[1..].copy_from_slice(&offset);
    // SAFETY: no title thread runs yet, and the replacement meets the same ABI.
    unsafe { os::write_code(site, &call) }
}

/// Turn the function entry at `entry`, whose first bytes must be `prologue` (whole
/// instructions, position independent, at least 5 bytes), into a jump to a thunk that runs
/// `before`, then the prologue, then the function from `entry + prologue.len()`. Refuses (and
/// changes nothing) if the bytes differ.
///
/// # Safety
/// `entry` is mapped title code that no thread runs yet, and no code jumps into the middle of
/// the prologue.
pub unsafe fn hook_entry(entry: usize, prologue: &[u8], before: Before) -> Result<(), Error> {
    if prologue.len() < 5 {
        return Err(Error::Short(prologue.len()));
    }
    // SAFETY: the caller's mapped code.
    let found = unsafe { std::slice::from_raw_parts(entry as *const u8, prologue.len()) };
    if found != prologue {
        return Err(Error::Bytes {
            at: entry,
            found: found.to_vec(),
        });
    }
    let thunk = place(
        entry,
        &before_thunk(before as usize, prologue, entry + prologue.len()),
    )?;
    let mut jump = vec![0xE9];
    jump.extend(rel32(entry + 5, thunk)?);
    jump.resize(prologue.len(), 0x90);
    // SAFETY: the caller's promise.
    unsafe { os::write_code(entry, &jump) }
}

/// A detour that runs once: the first thread to reach `entry` runs `before`, which must call
/// [`OneShot::undo`] (the bytes go back as they were), then the function runs from its first
/// byte as if nothing had happened. Unlike [`hook_entry`] it needs no knowledge of the
/// prologue: it keeps whatever 5 bytes are there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OneShot {
    pub entry: usize,
    pub original: [u8; 5],
}

impl OneShot {
    /// Place the detour.
    ///
    /// # Safety
    /// `entry` is mapped code that no thread runs yet, and `before` calls [`OneShot::undo`]
    /// before it returns.
    pub unsafe fn place(entry: usize, before: Before) -> Result<OneShot, Error> {
        let mut original = [0u8; 5];
        // SAFETY: the caller's mapped code.
        original.copy_from_slice(unsafe { std::slice::from_raw_parts(entry as *const u8, 5) });
        let thunk = place(entry, &before_thunk(before as usize, &[], entry))?;
        let mut jump = vec![0xE9];
        jump.extend(rel32(entry + 5, thunk)?);
        // SAFETY: the caller's promise.
        unsafe { os::write_code(entry, &jump) }?;
        Ok(OneShot { entry, original })
    }

    /// Whether the detour's jump is still in place (nothing wrote over it since).
    ///
    /// # Safety
    /// `entry` is still mapped.
    pub unsafe fn armed(&self) -> bool {
        // SAFETY: the caller's promise.
        let now = unsafe { std::slice::from_raw_parts(self.entry as *const u8, 5) };
        now[0] == 0xE9 && now != self.original
    }

    /// Put the original bytes back.
    ///
    /// # Safety
    /// Called from the detour's routine (the only thread at the entry), or while no thread
    /// runs the entry.
    pub unsafe fn undo(&self) -> Result<(), Error> {
        // SAFETY: the caller's promise.
        unsafe { os::write_code(self.entry, &self.original) }
    }
}

/// What a function's entry holds when the framework comes to hook it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// The title's own first bytes.
    Title,
    /// `E9 rel32`: a jump a runtime wrote, to this address.
    NearJump(usize),
    /// `FF 25 00000000` and an 8-byte address: a jump a runtime wrote, to that address.
    AbsoluteJump(usize),
}

/// The longest entry [`classify`] reads: an absolute jump.
pub const ENTRY_BYTES: usize = 14;

/// What `found` (the first bytes at `at`, at least [`ENTRY_BYTES`] or `title.len()`) holds;
/// `None` for anything but the title's bytes or one of the two jumps.
pub fn classify(at: usize, found: &[u8], title: &[u8]) -> Option<Entry> {
    if !title.is_empty() && found.starts_with(title) {
        return Some(Entry::Title);
    }
    match found {
        [0xE9, a, b, c, d, ..] => {
            let rel = i64::from(i32::from_le_bytes([*a, *b, *c, *d]));
            Some(Entry::NearJump((at as i64 + 5 + rel) as usize))
        }
        [0xFF, 0x25, 0, 0, 0, 0, rest @ ..] if rest.len() >= 8 => {
            let target = u64::from_le_bytes(rest[..8].try_into().ok()?) as usize;
            (target != 0).then_some(Entry::AbsoluteJump(target))
        }
        _ => None,
    }
}

/// The first bytes at `entry`, enough for [`classify`].
///
/// # Safety
/// `entry..entry + max(ENTRY_BYTES, title_len)` is mapped.
unsafe fn entry_bytes(entry: usize, title_len: usize) -> Vec<u8> {
    let len = ENTRY_BYTES.max(title_len);
    // SAFETY: the caller's mapped range.
    unsafe { std::slice::from_raw_parts(entry as *const u8, len) }.to_vec()
}

/// An absolute jump to `to`: `jmp [rip]` and the address.
fn absolute_jump(to: usize) -> Vec<u8> {
    let mut jump = vec![0xFF, 0x25, 0, 0, 0, 0];
    jump.extend((to as u64).to_le_bytes());
    jump
}

/// Runs `before` at `entry` first, whatever already hooks it: the title's first bytes (`title`,
/// whole position-independent instructions, at least 5) get an entry hook ([`hook_entry`]); a
/// runtime's jump there (`E9` or `FF 25`) is aimed at a thunk that runs `before`, then jumps where
/// the runtime's jump went. Any other bytes are refused and left untouched. Says what was there.
///
/// # Safety
/// `entry` is mapped code that no thread runs yet; a runtime's jump there leads to code that
/// takes the function's arguments as the function does.
pub unsafe fn chain_entry(entry: usize, title: &[u8], before: Before) -> Result<Entry, Error> {
    // SAFETY: the caller's mapped code.
    let found = unsafe { entry_bytes(entry, title.len()) };
    let refused = || Error::Bytes {
        at: entry,
        found: found.clone(),
    };
    let kind = classify(entry, &found, title).ok_or_else(refused)?;
    match kind {
        // SAFETY: the caller's promise.
        Entry::Title => unsafe { hook_entry(entry, title, before) }?,
        Entry::NearJump(to) => {
            let thunk = place(entry, &before_thunk(before as usize, &[], to))?;
            let mut jump = vec![0xE9];
            jump.extend(rel32(entry + 5, thunk)?);
            // SAFETY: the caller's promise.
            unsafe { os::write_code(entry, &jump) }?;
        }
        Entry::AbsoluteJump(to) => {
            let thunk = place(entry, &before_thunk(before as usize, &[], to))?;
            // SAFETY: the caller's promise; only the jump's address changes.
            unsafe { os::write_code(entry + 6, &(thunk as u64).to_le_bytes()) }?;
        }
    }
    Ok(kind)
}

/// Makes `replacement` (a function of the same ABI) run in place of the function at `entry`,
/// whatever already hooks it, with `original` set first to what it calls to go on: the title's
/// first bytes (`title`, whole position-independent instructions, at least 5) are copied to a
/// trampoline that resumes after them; a runtime's jump there (`E9` or `FF 25`) is aimed at the
/// replacement, and `original` is where it went. Any other bytes are refused and left untouched.
/// Says what was there.
///
/// # Safety
/// `entry` is mapped code that no thread runs yet; `replacement` has the function's ABI and stays
/// executable; a runtime's jump there leads to code with the function's ABI.
pub unsafe fn chain_detour(
    entry: usize,
    title: &[u8],
    replacement: usize,
    original: &std::sync::atomic::AtomicUsize,
) -> Result<Entry, Error> {
    use std::sync::atomic::Ordering;
    // SAFETY: the caller's mapped code.
    let found = unsafe { entry_bytes(entry, title.len()) };
    let refused = || Error::Bytes {
        at: entry,
        found: found.clone(),
    };
    let kind = classify(entry, &found, title).ok_or_else(refused)?;
    match kind {
        Entry::Title => {
            if title.len() < 5 {
                return Err(Error::Short(title.len()));
            }
            let mut trampoline = title.to_vec();
            trampoline.extend(absolute_jump(entry + title.len()));
            let trampoline = place(entry, &trampoline)?;
            let relay = place(entry, &absolute_jump(replacement))?;
            let mut jump = vec![0xE9];
            jump.extend(rel32(entry + 5, relay)?);
            jump.resize(title.len(), 0x90);
            original.store(trampoline, Ordering::Release);
            // SAFETY: the caller's promise.
            unsafe { os::write_code(entry, &jump) }?;
        }
        Entry::NearJump(to) => {
            let relay = place(entry, &absolute_jump(replacement))?;
            let mut jump = vec![0xE9];
            jump.extend(rel32(entry + 5, relay)?);
            original.store(to, Ordering::Release);
            // SAFETY: the caller's promise.
            unsafe { os::write_code(entry, &jump) }?;
        }
        Entry::AbsoluteJump(to) => {
            original.store(to, Ordering::Release);
            // SAFETY: the caller's promise; only the jump's address changes.
            unsafe { os::write_code(entry + 6, &(replacement as u64).to_le_bytes()) }?;
        }
    }
    Ok(kind)
}

#[cfg(test)]
mod entry_tests {
    use super::{Entry, classify};

    #[test]
    fn an_entry_is_the_titles_bytes_or_one_of_two_jumps() {
        let title = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x60];
        let mut found = title.to_vec();
        found.resize(14, 0xCC);
        assert_eq!(classify(0x1000, &found, &title), Some(Entry::Title));
        let mut near = vec![0xE9];
        near.extend((-0x100i32).to_le_bytes());
        near.resize(14, 0xCC);
        assert_eq!(
            classify(0x1000, &near, &title),
            Some(Entry::NearJump(0x1000 + 5 - 0x100))
        );
        let mut far = vec![0xFF, 0x25, 0, 0, 0, 0];
        far.extend(0x7FF6_1234_5678u64.to_le_bytes());
        assert_eq!(
            classify(0x1000, &far, &title),
            Some(Entry::AbsoluteJump(0x7FF6_1234_5678))
        );
        // `jmp [rip+8]`, a null address, a short read and other code are not recognised.
        let mut displaced = far.clone();
        displaced[2] = 8;
        for other in [
            displaced,
            [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0].to_vec(),
            vec![0xFF, 0x25, 0, 0, 0, 0, 1],
            vec![0x90; 14],
            vec![
                0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0, 0, 0, 0, 0, 0, 0,
            ],
        ] {
            assert_eq!(classify(0x1000, &other, &title), None, "{other:02x?}");
        }
    }
}

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SEEN: Mutex<Vec<Regs>> = Mutex::new(Vec::new());

    extern "C" fn target(a: u64, b: u64, c: u64, d: u64) -> u64 {
        a * 1000 + b * 100 + c * 10 + d
    }

    extern "C" fn replacement(a: u64, b: u64, c: u64, d: u64) -> u64 {
        a + b + c + d
    }

    unsafe extern "C" fn record(regs: *mut Regs) {
        // SAFETY: the thunk's saved registers.
        SEEN.lock().unwrap().push(unsafe { *regs });
    }

    /// `sub rsp,0x28; call target; add rsp,0x28; ret` on a page of ours near `target`: the
    /// probe function and the call site in it.
    fn probe() -> (usize, extern "C" fn(u64, u64, u64, u64) -> u64) {
        let t = target as *const () as usize;
        let mut code = vec![
            0x48, 0x83, 0xEC, 0x28, 0xE8, 0, 0, 0, 0, 0x48, 0x83, 0xC4, 0x28, 0xC3,
        ];
        let page = os::near(t).unwrap() as usize;
        code[5..9].copy_from_slice(&rel32(page + 9, t).unwrap());
        // SAFETY: our fresh page, not running.
        unsafe { os::write_code(page, &code) }.unwrap();
        os::executable(page);
        // SAFETY: the code just written is that function.
        (page + 4, unsafe {
            std::mem::transmute::<usize, extern "C" fn(u64, u64, u64, u64) -> u64>(page)
        })
    }

    #[test]
    fn a_call_is_recognised_by_its_bytes() {
        let (site, target) = (0x1_4000_1000usize, 0x1_4000_1040usize);
        let mut code = vec![0xE8];
        code.extend(((target - site - 5) as i32).to_le_bytes());
        assert!(is_call_to(&code, site, target));
        assert!(!is_call_to(&code, site, target + 1));
        code[0] = 0xE9;
        assert!(!is_call_to(&code, site, target));
        assert!(!is_call_to(&code[..4], site, target));
    }

    #[test]
    fn a_redirected_call_runs_the_routine_then_the_target_with_the_same_registers() {
        let t = target as *const () as usize;
        let (site, f) = probe();
        // SAFETY: our page, not running. A wrong target is refused.
        assert!(unsafe { redirect_call(site, t + 1, record) }.is_err());
        // SAFETY: as above.
        unsafe { redirect_call(site, t, record) }.unwrap();
        SEEN.lock().unwrap().clear();
        assert_eq!(f(1, 2, 3, 4), 1234);
        assert_eq!(f(5, 6, 7, 8), 5678);
        let seen = SEEN.lock().unwrap().clone();
        assert_eq!(seen.len(), 2);
        assert_eq!(
            (seen[0].rcx, seen[0].rdx, seen[0].r8, seen[0].r9),
            (1, 2, 3, 4)
        );
        assert_eq!(seen[0].ret as usize, site + 5);
    }

    #[test]
    fn a_replaced_call_runs_the_replacement_with_the_callers_arguments() {
        let t = target as *const () as usize;
        let (site, f) = probe();
        assert_eq!(f(1, 2, 3, 4), 1234);
        // SAFETY: our page, not running.
        assert!(unsafe { replace_call(site, t + 1, replacement as *const () as usize) }.is_err());
        // SAFETY: as above; the replacement has the target's ABI.
        unsafe { replace_call(site, t, replacement as *const () as usize) }.unwrap();
        assert_eq!(f(1, 2, 3, 4), 10);
        assert_eq!(f(5, 6, 7, 8), 26);
    }

    static ENTRY: Mutex<Option<OneShot>> = Mutex::new(None);
    static FIRED: AtomicUsize = AtomicUsize::new(0);
    static ENTRY_SEEN: Mutex<Vec<Regs>> = Mutex::new(Vec::new());

    unsafe extern "C" fn record_entry(regs: *mut Regs) {
        // SAFETY: the thunk's saved registers.
        ENTRY_SEEN.lock().unwrap().push(unsafe { *regs });
    }

    unsafe extern "C" fn once(regs: *mut Regs) {
        FIRED.fetch_add(1, Ordering::SeqCst);
        // SAFETY: the thunk's saved registers.
        ENTRY_SEEN.lock().unwrap().push(unsafe { *regs });
        let shot = ENTRY.lock().unwrap().expect("placed");
        // SAFETY: called from the detour's routine.
        unsafe { shot.undo() }.unwrap();
    }

    #[test]
    fn an_entry_hook_and_a_one_shot_detour_see_the_arguments() {
        // push rsi; push rdi; push rbx; sub rsp,0x20 | lea rax,[rcx+rdx] |
        // add rsp,0x20; pop rbx; pop rdi; pop rsi; ret
        let prologue = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];
        let mut code = prologue.to_vec();
        code.extend([
            0x48, 0x8D, 0x04, 0x11, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3,
        ]);
        let page = os::near(record as *const () as usize).unwrap() as usize;
        // SAFETY: our page, not running.
        unsafe { os::write_code(page, &code) }.unwrap();
        os::executable(page);
        // SAFETY: that function.
        let f: extern "C" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(page) };

        // The one-shot detour: the routine runs once, the function every time.
        FIRED.store(0, Ordering::SeqCst);
        // SAFETY: our page, not running; `once` undoes it.
        let shot = unsafe { OneShot::place(page, once) }.unwrap();
        // SAFETY: our page.
        assert!(unsafe { shot.armed() });
        *ENTRY.lock().unwrap() = Some(shot);
        assert_eq!(f(40, 2), 42);
        assert_eq!(f(7, 8), 15);
        assert_eq!(FIRED.load(Ordering::SeqCst), 1);
        // SAFETY: our page.
        assert!(!unsafe { shot.armed() });
        assert_eq!(
            // SAFETY: our page.
            unsafe { std::slice::from_raw_parts(page as *const u8, 7) },
            &prologue
        );

        // Then an entry hook on the same function, which checks the prologue.
        // SAFETY: our page, not running.
        assert!(
            unsafe { hook_entry(page, &[0x55, 0x57, 0x53, 0x48, 0x83], record_entry) }.is_err()
        );
        // SAFETY: as above.
        unsafe { hook_entry(page, &prologue, record_entry) }.unwrap();
        ENTRY_SEEN.lock().unwrap().clear();
        assert_eq!(f(40, 2), 42);
        let seen = ENTRY_SEEN.lock().unwrap().clone();
        assert_eq!((seen[0].rcx, seen[0].rdx), (40, 2));
    }

    #[test]
    fn a_slot_is_written_whatever_its_protection() {
        static SLOT: AtomicUsize = AtomicUsize::new(7);
        let at = &SLOT as *const AtomicUsize as usize;
        // SAFETY: our own aligned slot.
        assert_eq!(unsafe { write_slot(at, 9) }, Ok(7));
        assert_eq!(SLOT.load(Ordering::SeqCst), 9);
    }

    /// `push rsi; push rdi; push rbx; sub rsp,0x20`: the chained tests' functions' first bytes.
    const TITLE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20];

    /// A function `rcx + rdx` beginning with [`TITLE`], on a page of ours near our code.
    fn sum() -> (usize, extern "C" fn(u64, u64) -> u64) {
        let mut code = TITLE.to_vec();
        code.extend([
            0x48, 0x8D, 0x04, 0x11, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3,
        ]);
        let page = os::near(record as *const () as usize).unwrap() as usize;
        // SAFETY: our page, not running.
        unsafe { os::write_code(page, &code) }.unwrap();
        os::executable(page);
        // SAFETY: that function.
        (page, unsafe {
            std::mem::transmute::<usize, extern "C" fn(u64, u64) -> u64>(page)
        })
    }

    /// A replacement that calls on through its own static, set by the detour that placed it:
    /// one per test and layer, so that tests running at once do not share them.
    macro_rules! layer {
        ($name:ident, $original:ident, |$a:ident, $b:ident, $on:ident| $body:expr) => {
            static $original: AtomicUsize = AtomicUsize::new(0);
            extern "C" fn $name($a: u64, $b: u64) -> u64 {
                // SAFETY: set to a function of this ABI before the jump was written.
                let $on: extern "C" fn(u64, u64) -> u64 =
                    unsafe { std::mem::transmute($original.load(Ordering::Acquire)) };
                $body
            }
        };
    }

    // The runtime's hook in these tests adds 1000; the framework's doubles the first argument.
    layer!(inner_one, INNER_ONE, |a, b, on| on(a, b) + 1000);
    layer!(outer_one, OUTER_ONE, |a, b, on| on(a * 2, b));
    layer!(outer_two, OUTER_TWO, |a, b, on| on(a * 2, b));
    layer!(inner_three, INNER_THREE, |a, b, on| on(a, b) + 1000);
    layer!(outer_three, OUTER_THREE, |a, b, on| on(a * 2, b));

    #[test]
    fn a_detour_replaces_the_titles_entry_and_chains_a_runtimes_near_jump() {
        let (page, f) = sum();
        assert_eq!(f(3, 4), 7);
        // The runtime goes first: the title's bytes become its jump.
        // SAFETY: our page, not running; `inner` has the function's ABI.
        let kind =
            unsafe { chain_detour(page, &TITLE, inner_one as *const () as usize, &INNER_ONE) };
        assert_eq!(kind, Ok(Entry::Title));
        assert_eq!(f(3, 4), 1007);
        // SAFETY: our page.
        assert_eq!(unsafe { *(page as *const u8) }, 0xE9);
        // Then the framework, which runs first and goes on into the runtime's hook.
        // SAFETY: as above.
        let kind =
            unsafe { chain_detour(page, &TITLE, outer_one as *const () as usize, &OUTER_ONE) };
        assert!(matches!(kind, Ok(Entry::NearJump(_))), "{kind:?}");
        assert_eq!(f(3, 4), 1010);
    }

    #[test]
    fn a_detour_chains_a_runtimes_absolute_jump() {
        let (page, f) = sum();
        let target = page + 0x200;
        let mut code = TITLE.to_vec();
        code.extend([
            0x48, 0x8D, 0x04, 0x11, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3,
        ]);
        // The function moved to +0x200, its entry an absolute jump there.
        // SAFETY: our page, not running.
        unsafe { os::write_code(target, &code) }.unwrap();
        // SAFETY: as above.
        unsafe { os::write_code(page, &absolute_jump(target)) }.unwrap();
        assert_eq!(f(3, 4), 7);
        // SAFETY: as above; `outer` has the function's ABI.
        let kind =
            unsafe { chain_detour(page, &TITLE, outer_two as *const () as usize, &OUTER_TWO) };
        assert_eq!(kind, Ok(Entry::AbsoluteJump(target)));
        assert_eq!(f(3, 4), 10);
    }

    static CHAINED: Mutex<Vec<Regs>> = Mutex::new(Vec::new());

    unsafe extern "C" fn record_chained(regs: *mut Regs) {
        // SAFETY: the thunk's saved registers.
        CHAINED.lock().unwrap().push(unsafe { *regs });
    }

    #[test]
    fn an_entry_hook_chains_both_jumps_and_refuses_other_bytes() {
        // A runtime's near jump: its hook still runs, after ours.
        let (page, f) = sum();
        // SAFETY: our page, not running.
        unsafe {
            chain_detour(
                page,
                &TITLE,
                inner_three as *const () as usize,
                &INNER_THREE,
            )
        }
        .unwrap();
        CHAINED.lock().unwrap().clear();
        // SAFETY: as above.
        let kind = unsafe { chain_entry(page, &TITLE, record_chained) };
        assert!(matches!(kind, Ok(Entry::NearJump(_))), "{kind:?}");
        assert_eq!(f(5, 6), 1011);
        let seen = CHAINED.lock().unwrap().clone();
        assert_eq!((seen.len(), seen[0].rcx, seen[0].rdx), (1, 5, 6));

        // The title's own bytes: a plain entry hook.
        let (page, f) = sum();
        CHAINED.lock().unwrap().clear();
        // SAFETY: as above.
        assert_eq!(
            unsafe { chain_entry(page, &TITLE, record_chained) },
            Ok(Entry::Title)
        );
        assert_eq!(f(1, 2), 3);
        assert_eq!(CHAINED.lock().unwrap().len(), 1);

        // An absolute jump.
        let (page, f) = sum();
        let moved = page + 0x200;
        let mut code = TITLE.to_vec();
        code.extend([
            0x48, 0x8D, 0x04, 0x11, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3,
        ]);
        // SAFETY: as above.
        unsafe { os::write_code(moved, &code) }.unwrap();
        // SAFETY: as above.
        unsafe { os::write_code(page, &absolute_jump(moved)) }.unwrap();
        CHAINED.lock().unwrap().clear();
        // SAFETY: as above.
        assert_eq!(
            unsafe { chain_entry(page, &TITLE, record_chained) },
            Ok(Entry::AbsoluteJump(moved))
        );
        assert_eq!(f(8, 9), 17);
        assert_eq!(CHAINED.lock().unwrap().len(), 1);

        // Anything else: refused, and the bytes stay as they were.
        let (page, _) = sum();
        let other = [0x55, 0x48, 0x89, 0xE5, 0x90, 0x90, 0x90];
        // SAFETY: as above.
        unsafe { os::write_code(page, &other) }.unwrap();
        // SAFETY: as above.
        let refused = unsafe { chain_entry(page, &TITLE, record_chained) };
        assert!(matches!(refused, Err(Error::Bytes { .. })), "{refused:?}");
        // SAFETY: as above.
        let refused = unsafe {
            chain_detour(
                page,
                &TITLE,
                outer_three as *const () as usize,
                &OUTER_THREE,
            )
        };
        assert!(matches!(refused, Err(Error::Bytes { .. })), "{refused:?}");
        // SAFETY: our page.
        assert_eq!(
            unsafe { std::slice::from_raw_parts(page as *const u8, 7) },
            &other
        );
    }

    #[test]
    fn our_code_is_executable_and_our_data_is_not() {
        assert!(is_code(record as *const () as usize));
        static DATA: AtomicUsize = AtomicUsize::new(0);
        assert!(!is_code(&DATA as *const AtomicUsize as usize));
        assert!(!is_code(0));
    }
}
