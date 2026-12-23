// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The host table when no runtime gives one: the framework fills the same [`HostV1`] itself,
//! so the features see no difference. `read` is a checked read in this process; `hook`,
//! `redirect` and `replace` are `romevi_game::callhook`, refused outside the title's image and
//! outside the attach (as the runtime refuses them); `native_ui` says a page has the mouse.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use romevi_abi::{Before, HOST_VERSION, HostV1};

/// The title's image, for the bounds of the patching calls.
static REGION: OnceLock<(u64, u64)> = OnceLock::new();
/// Only while attaching may hooks be placed.
static REGISTERING: AtomicBool = AtomicBool::new(false);

/// The table for the title mapped at `base` (`size` bytes) whose original has `blake3`.
pub fn table(base: u64, size: u64, blake3: [u8; 32]) -> HostV1 {
    let _ = REGION.set((base, size));
    HostV1 {
        version: HOST_VERSION,
        size: size_of::<HostV1>() as u32,
        image_base: base,
        image_size: size,
        image_blake3: blake3,
        read,
        hook,
        redirect,
        replace,
        native_ui,
    }
}

/// Run `attach` with the patching calls allowed.
pub fn registering<R>(attach: impl FnOnce() -> R) -> R {
    REGISTERING.store(true, Ordering::Release);
    let result = attach();
    REGISTERING.store(false, Ordering::Release);
    result
}

fn inside(address: u64, length: usize) -> Option<usize> {
    let &(base, size) = REGION.get()?;
    let end = address.checked_add(length as u64)?;
    (address >= base && end <= base.checked_add(size)?)
        .then(|| usize::try_from(address).ok())
        .flatten()
}

unsafe extern "C" fn read(address: u64, out: *const u8, length: usize) -> u32 {
    if out.is_null() || length > 1024 * 1024 {
        return 0;
    }
    let Ok(address) = usize::try_from(address) else {
        return 0;
    };
    // SAFETY: the caller's writable buffer of `length` bytes (the ABI's `*const` is the
    // runtime's spelling of the output).
    let out = unsafe { std::slice::from_raw_parts_mut(out.cast_mut(), length) };
    u32::from(super::os::read(address, out))
}

unsafe extern "C" fn hook(address: u64, expected: *const u8, length: usize, before: Before) -> i32 {
    if !REGISTERING.load(Ordering::Acquire) || expected.is_null() || !(5..=64).contains(&length) {
        return -1;
    }
    let Some(address) = inside(address, length) else {
        return -1;
    };
    // SAFETY: the caller's expected bytes.
    let prologue = unsafe { std::slice::from_raw_parts(expected, length) };
    // SAFETY: the title's code, checked byte for byte; no title code runs during the attach.
    match unsafe { romevi_game::callhook::hook_entry(address, prologue, before) } {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

unsafe extern "C" fn redirect(site: u64, target: u64, before: Before) -> i32 {
    if !REGISTERING.load(Ordering::Acquire) {
        return -1;
    }
    let (Some(site), Some(target)) = (inside(site, 5), inside(target, 1)) else {
        return -1;
    };
    // SAFETY: as above; the call is checked before it is patched.
    match unsafe { romevi_game::callhook::redirect_call(site, target, before) } {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

unsafe extern "C" fn replace(site: u64, target: u64, replacement: u64) -> i32 {
    if !REGISTERING.load(Ordering::Acquire) {
        return -1;
    }
    let (Some(site), Some(target), Ok(replacement)) = (
        inside(site, 5),
        inside(target, 1),
        usize::try_from(replacement),
    ) else {
        return -1;
    };
    // SAFETY: as above; the framework's replacement has the target's ABI.
    match unsafe { romevi_game::callhook::replace_call(site, target, replacement) } {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

/// Bit 0 while a page has the mouse. The runtime's map and wheel bits, and the runtime's own menu,
/// are the runtime's private state and not read: they stay 0.
extern "C" fn native_ui() -> u32 {
    u32::from(super::gate::Held::now().pointer)
}

#[cfg(test)]
mod tests {
    use super::*;

    static CODE: [u8; 16] = [
        0xE8, 0, 0, 0, 0, 0xC3, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90,
    ];

    unsafe extern "C" fn nothing(_: *mut romevi_abi::Regs) {}

    #[test]
    fn the_framework_fills_the_table_the_runtime_would_give() {
        let base = CODE.as_ptr() as u64;
        let host = table(base, CODE.len() as u64, [7; 32]);
        assert_eq!(host.version, HOST_VERSION);
        assert_eq!(host.size as usize, 96);
        assert_eq!((host.image_base, host.image_size), (base, 16));
        assert_eq!(host.image_blake3, [7; 32]);
        // `read` copies what is there and refuses what is not mapped or too long.
        let mut out = [0u8; 6];
        // SAFETY: our buffer.
        assert_eq!(unsafe { (host.read)(base, out.as_mut_ptr(), 6) }, 1);
        assert_eq!(&out, &CODE[..6]);
        // SAFETY: as above.
        assert_eq!(unsafe { (host.read)(0x10, out.as_mut_ptr(), 6) }, 0);
        // SAFETY: as above.
        assert_eq!(unsafe { (host.read)(base, out.as_mut_ptr(), 2 << 20) }, 0);
        // Patching only while attaching, and only inside the image: nothing here is patched,
        // the call at the start does not call itself and the target is outside.
        // SAFETY: refused before any byte is written.
        assert_eq!(unsafe { (host.redirect)(base, base, nothing) }, -1);
        registering(|| {
            // SAFETY: refused: not a call to `base + 0x100`, which is outside anyway.
            assert_eq!(unsafe { (host.redirect)(base, base + 0x100, nothing) }, -1);
            // SAFETY: refused: outside the image.
            assert_eq!(unsafe { (host.replace)(0x1000, 0x1000, 0) }, -1);
            // SAFETY: refused: bytes differ from what is there.
            assert_eq!(
                unsafe { (host.hook)(base, [0x55; 5].as_ptr(), 5, nothing) },
                -1
            );
        });
        assert_eq!((host.native_ui)() & !1, 0);
    }
}
