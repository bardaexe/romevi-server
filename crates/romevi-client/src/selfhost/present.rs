// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pages over the game without a runtime's present hook: the framework's own, on the real
//! swap chain.
//!
//! - **The swap chains.** Early (before the runtime makes its own), the framework makes a DXGI factory
//!   and swaps four slots of its method table, which every factory of that class shares:
//!   `CreateSwapChain`, `CreateSwapChainForHwnd`, `CreateSwapChainForCoreWindow` and
//!   `CreateSwapChainForComposition`. Each calls the original, then notes the command queue
//!   (their first argument, for Direct3D 12) and the window, and swaps five slots of the new
//!   swap chain's table: `Present`, `ResizeBuffers`, `Present1`, `SetColorSpace1` and
//!   `ResizeBuffers1`. A swap chain made before that still has its queue: Direct3D 12's
//!   `GetDevice` gives it.
//! - **A frame.** In `Present`, before the original: `ring.rs`.
//! - **Order.** The real swap chain is the one frame generation (DLSS, FSR, XeSS) presents
//!   through, so the pages go over every frame shown, generated ones too; and the slots are
//!   swapped in the table, ahead of the code that Steam's and OBS's overlays patch, so they draw
//!   over the pages.

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{IUnknown, Interface};

use super::{os, ring};

type Hresult = i32;

/// The factory's slots swapped, by number, and ours.
const FACTORY_SLOTS: [usize; 4] = [10, 15, 16, 24];
/// The swap chain's: Present, ResizeBuffers, Present1, SetColorSpace1, ResizeBuffers1.
const PRESENT: usize = 8;
const RESIZE: usize = 13;
const PRESENT1: usize = 22;
const COLOR_SPACE: usize = 38;
const RESIZE1: usize = 39;
const CHAIN_SLOTS: [usize; 5] = [PRESENT, RESIZE, PRESENT1, COLOR_SPACE, RESIZE1];

/// What each swapped table held: (table, slot) → the original.
static ORIGINALS: Mutex<Vec<(usize, usize, usize)>> = Mutex::new(Vec::new());
static INSTALLED: AtomicBool = AtomicBool::new(false);

fn original(object: *mut c_void, slot: usize) -> Option<usize> {
    // SAFETY: a COM object: its first field is its table.
    let table = unsafe { *object.cast::<usize>() };
    ORIGINALS
        .lock()
        .ok()?
        .iter()
        .find(|(t, s, _)| *t == table && *s == slot)
        .map(|(_, _, o)| *o)
}

/// Swap `slot` of the table at `table` for `ours`, once per table.
fn swap(table: usize, slot: usize, ours: usize) {
    let Ok(mut originals) = ORIGINALS.lock() else {
        return;
    };
    if originals.iter().any(|(t, s, _)| *t == table && *s == slot) {
        return;
    }
    let at = table + slot * 8;
    // SAFETY: a COM method table's slot; DXGI's tables are shared and read-only, so the page
    // is made writable for the write.
    match unsafe { romevi_game::callhook::write_slot(at, ours) } {
        Ok(was) if was != ours => originals.push((table, slot, was)),
        Ok(_) => {}
        Err(error) => tracing::warn!("pages: a DXGI method could not be taken: {error}"),
    }
}

/// Swap the factory's slots, before the runtime makes its swap chain.
pub fn install() {
    if INSTALLED.swap(true, Ordering::AcqRel) {
        return;
    }
    // SAFETY: a plain factory, only to find its table.
    let factory: windows::core::Result<IDXGIFactory2> =
        unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) };
    let factory = match factory {
        Ok(factory) => factory,
        Err(error) => {
            tracing::warn!("pages: no DXGI factory ({error}); pages will not be drawn");
            return;
        }
    };
    // SAFETY: a live COM object: its first field is its table.
    let table = unsafe { *factory.as_raw().cast::<usize>() };
    let ours = [
        create_swap_chain as *const () as usize,
        create_for_hwnd as *const () as usize,
        create_for_core_window as *const () as usize,
        create_for_composition as *const () as usize,
    ];
    for (slot, ours) in FACTORY_SLOTS.into_iter().zip(ours) {
        swap(table, slot, ours);
    }
    tracing::info!("pages: DXGI's swap chain creation is watched");
}

/// A swap chain was made on `queue` (maybe not a queue: Direct3D 11) for `hwnd`.
fn made(queue: *mut c_void, chain: *mut c_void, hwnd: os::Hwnd) {
    if chain.is_null() {
        return;
    }
    // SAFETY: a live COM object: its first field is its table.
    let table = unsafe { *chain.cast::<usize>() };
    let ours = [
        present as *const () as usize,
        resize as *const () as usize,
        present1 as *const () as usize,
        color_space as *const () as usize,
        resize1 as *const () as usize,
    ];
    for (slot, ours) in CHAIN_SLOTS.into_iter().zip(ours) {
        swap(table, slot, ours);
    }
    // SAFETY: borrowed for the call.
    let queue = unsafe { IUnknown::from_raw_borrowed(&queue) }
        .and_then(|q| q.cast::<ID3D12CommandQueue>().ok());
    ring::queue(chain as usize, queue);
    if !hwnd.is_null() {
        super::window::subclass(hwnd);
    }
    tracing::info!("pages: the game's swap chain is known");
}

unsafe extern "system" fn create_swap_chain(
    this: *mut c_void,
    device: *mut c_void,
    desc: *const DXGI_SWAP_CHAIN_DESC,
    out: *mut *mut c_void,
) -> Hresult {
    type F = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const DXGI_SWAP_CHAIN_DESC,
        *mut *mut c_void,
    ) -> Hresult;
    let Some(f) = original(this, 10) else {
        return E_FAIL;
    };
    // SAFETY: the original, same signature.
    let f: F = unsafe { std::mem::transmute(f) };
    // SAFETY: the caller's arguments.
    let result = unsafe { f(this, device, desc, out) };
    if result >= 0 && !out.is_null() && !desc.is_null() {
        // SAFETY: on success, `out` holds the swap chain; `desc` is the caller's.
        unsafe { made(device, *out, (*desc).OutputWindow.0) };
    }
    result
}

unsafe extern "system" fn create_for_hwnd(
    this: *mut c_void,
    device: *mut c_void,
    hwnd: os::Hwnd,
    desc: *const c_void,
    fullscreen: *const c_void,
    output: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    type F = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        os::Hwnd,
        *const c_void,
        *const c_void,
        *mut c_void,
        *mut *mut c_void,
    ) -> Hresult;
    let Some(f) = original(this, 15) else {
        return E_FAIL;
    };
    // SAFETY: the original, same signature.
    let f: F = unsafe { std::mem::transmute(f) };
    // SAFETY: the caller's arguments.
    let result = unsafe { f(this, device, hwnd, desc, fullscreen, output, out) };
    if result >= 0 && !out.is_null() {
        // SAFETY: on success, `out` holds the swap chain.
        made(device, unsafe { *out }, hwnd);
    }
    result
}

unsafe extern "system" fn create_for_core_window(
    this: *mut c_void,
    device: *mut c_void,
    window: *mut c_void,
    desc: *const c_void,
    output: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    type F = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *const c_void,
        *mut c_void,
        *mut *mut c_void,
    ) -> Hresult;
    let Some(f) = original(this, 16) else {
        return E_FAIL;
    };
    // SAFETY: the original, same signature.
    let f: F = unsafe { std::mem::transmute(f) };
    // SAFETY: the caller's arguments.
    let result = unsafe { f(this, device, window, desc, output, out) };
    if result >= 0 && !out.is_null() {
        // SAFETY: on success, `out` holds the swap chain.
        made(device, unsafe { *out }, std::ptr::null_mut());
    }
    result
}

unsafe extern "system" fn create_for_composition(
    this: *mut c_void,
    device: *mut c_void,
    desc: *const c_void,
    output: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    type F = unsafe extern "system" fn(
        *mut c_void,
        *mut c_void,
        *const c_void,
        *mut c_void,
        *mut *mut c_void,
    ) -> Hresult;
    let Some(f) = original(this, 24) else {
        return E_FAIL;
    };
    // SAFETY: the original, same signature.
    let f: F = unsafe { std::mem::transmute(f) };
    // SAFETY: the caller's arguments.
    let result = unsafe { f(this, device, desc, output, out) };
    if result >= 0 && !out.is_null() {
        // SAFETY: on success, `out` holds the swap chain.
        made(device, unsafe { *out }, std::ptr::null_mut());
    }
    result
}

const E_FAIL: Hresult = 0x8000_4005_u32 as i32;
const DXGI_PRESENT_TEST: u32 = 1;

thread_local! {
    /// Inside a present of ours: a Present1 that calls Present (or the reverse) draws once.
    static PRESENTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn presenting(chain: *mut c_void, flags: u32) {
    if flags & DXGI_PRESENT_TEST != 0 || PRESENTING.get() {
        return;
    }
    PRESENTING.set(true);
    let _ = std::panic::catch_unwind(|| ring::frame(chain));
}

unsafe extern "system" fn present(this: *mut c_void, interval: u32, flags: u32) -> Hresult {
    let Some(f) = original(this, PRESENT) else {
        return E_FAIL;
    };
    let outer = !PRESENTING.get();
    presenting(this, flags);
    // SAFETY: the original, same signature, the caller's arguments.
    let f: unsafe extern "system" fn(*mut c_void, u32, u32) -> Hresult =
        unsafe { std::mem::transmute(f) };
    let result = unsafe { f(this, interval, flags) };
    if outer {
        PRESENTING.set(false);
    }
    result
}

unsafe extern "system" fn present1(
    this: *mut c_void,
    interval: u32,
    flags: u32,
    parameters: *const c_void,
) -> Hresult {
    let Some(f) = original(this, PRESENT1) else {
        return E_FAIL;
    };
    let outer = !PRESENTING.get();
    presenting(this, flags);
    // SAFETY: the original, same signature, the caller's arguments.
    let f: unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void) -> Hresult =
        unsafe { std::mem::transmute(f) };
    let result = unsafe { f(this, interval, flags, parameters) };
    if outer {
        PRESENTING.set(false);
    }
    result
}

unsafe extern "system" fn resize(
    this: *mut c_void,
    count: u32,
    width: u32,
    height: u32,
    format: i32,
    flags: u32,
) -> Hresult {
    let Some(f) = original(this, RESIZE) else {
        return E_FAIL;
    };
    ring::settle(this as usize);
    // SAFETY: the original, same signature, the caller's arguments.
    let f: unsafe extern "system" fn(*mut c_void, u32, u32, u32, i32, u32) -> Hresult =
        unsafe { std::mem::transmute(f) };
    unsafe { f(this, count, width, height, format, flags) }
}

unsafe extern "system" fn resize1(
    this: *mut c_void,
    count: u32,
    width: u32,
    height: u32,
    format: i32,
    flags: u32,
    masks: *const u32,
    queues: *const *mut c_void,
) -> Hresult {
    let Some(f) = original(this, RESIZE1) else {
        return E_FAIL;
    };
    ring::settle(this as usize);
    type F = unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        u32,
        i32,
        u32,
        *const u32,
        *const *mut c_void,
    ) -> Hresult;
    // SAFETY: the original, same signature, the caller's arguments.
    let f: F = unsafe { std::mem::transmute(f) };
    unsafe { f(this, count, width, height, format, flags, masks, queues) }
}

unsafe extern "system" fn color_space(this: *mut c_void, space: i32) -> Hresult {
    let Some(f) = original(this, COLOR_SPACE) else {
        return E_FAIL;
    };
    // SAFETY: the original, same signature, the caller's arguments.
    let f: unsafe extern "system" fn(*mut c_void, i32) -> Hresult =
        unsafe { std::mem::transmute(f) };
    let result = unsafe { f(this, space) };
    if result >= 0 {
        let hdr = space == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020.0;
        ring::hdr(this as usize, hdr);
        tracing::info!(
            "pages: the game presents in {}",
            if hdr { "HDR10" } else { "SDR" }
        );
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_method_numbers_are_dxgis() {
        // IDXGIFactory: CreateSwapChain is the 11th method (after IUnknown's 3, IDXGIObject's 4,
        // EnumAdapters, MakeWindowAssociation, GetWindowAssociation).
        assert_eq!(FACTORY_SLOTS[0], 3 + 4 + 3);
        // IDXGISwapChain: Present follows IDXGIDeviceSubObject's GetDevice (7).
        assert_eq!(PRESENT, 3 + 4 + 1);
        // IDXGISwapChain1 adds 11 after the 18 of IDXGISwapChain; Present1 is its 5th.
        assert_eq!(PRESENT1, 18 + 4);
        // IDXGISwapChain2 adds 7 (to 36); IDXGISwapChain3: GetCurrentBackBufferIndex,
        // CheckColorSpaceSupport, SetColorSpace1, ResizeBuffers1.
        assert_eq!((COLOR_SPACE, RESIZE1), (29 + 7 + 2, 29 + 7 + 3));
    }
}
