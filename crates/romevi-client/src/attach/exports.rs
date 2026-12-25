// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The four `extern "C"` entry points the game runtime calls.

use std::sync::atomic::{AtomicBool, Ordering};

use romevi_abi::HostV1;

use crate::platform::storage;

use super::setup::attach;

static ATTACHED: AtomicBool = AtomicBool::new(false);

/// The build's session protocol, kept in the DLL's data for the launcher to read from the file
/// before it starts the game (`romevi_session::mark`). Nothing reads it in the game.
#[used]
static PROTOCOL_MARK: romevi_session::mark::Mark = romevi_session::PROTOCOL_MARK;

/// Results the runtime understands.
const OK: i32 = 0;
const REFUSED: i32 = -1;

/// The runtime tells the framework which save scope the game uses. 0 accepts it.
///
/// # Safety
/// `world` points to `length` readable bytes, or is null with `length` 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_storage_context_v1(
    online: u32,
    world: *const u8,
    length: usize,
) -> i32 {
    if length > crate::platform::storage::WORLD_ID_DIGITS || (world.is_null() && length != 0) {
        return REFUSED;
    }
    let world = if length == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(world, length) }
    };
    match storage::parse(online, world) {
        Some(scope) if storage::accept(&scope) => OK,
        _ => REFUSED,
    }
}

/// The runtime's input poll: the pages (NUI) of the server's resources get the mouse and
/// keyboard while one has the focus, and the answer says so (`crate::pages::host`).
///
/// # Safety
/// `input` is valid for the call, and its keys for their count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_input_v1(input: *const crate::pages::host::Input) -> u32 {
    std::panic::catch_unwind(|| {
        // Under the join's loading screen the pages take no keys or mouse, and voice reads none.
        if crate::platform::join::hides_ui() {
            return 0;
        }
        // SAFETY: the caller's contract, passed on.
        let taken = unsafe { crate::pages::host::input(input) };
        // SAFETY: as above.
        let held = unsafe { crate::pages::host::keys_for_functions(input, taken) };
        if let Some(held) = held {
            let page_has_keyboard = taken & crate::pages::host::KEYBOARD != 0;
            crate::voice::keys(&held.codes, held.blocked, page_has_keyboard);
            crate::capture::keys(&held.codes, std::time::Instant::now());
        }
        taken
    })
    .unwrap_or(0)
}

/// A frame is about to be presented: the pages are drawn over it (`crate::pages::compose`).
/// With the drawing layer off (`ROMEVI_DRAWING_LAYER=0`, a safe start) it returns at once.
///
/// # Safety
/// `present` is valid for the call, as `crate::pages::compose::Present` says.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_present_v1(present: *const crate::pages::compose::Present) {
    let _ = std::panic::catch_unwind(|| unsafe { crate::pages::compose::present(present) });
}

/// The runtime hands over its table: check the game, fill in the environment, install the frame
/// driver. Hooks can only be installed during this call.
///
/// # Safety
/// `host` points to a valid [`HostV1`] for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_attach_host_v1(host: *const HostV1) -> i32 {
    if host.is_null() || ATTACHED.swap(true, Ordering::SeqCst) {
        return REFUSED;
    }
    let host = unsafe { *host };
    match std::panic::catch_unwind(|| attach(&host)) {
        Ok(Ok(())) => OK,
        Ok(Err(error)) => {
            tracing::error!("ROME VI could not attach: {error}");
            REFUSED
        }
        Err(_) => REFUSED,
    }
}
