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

/// The runtime's input poll: the player's own overlay, the pages (NUI) of the server's resources
/// or nobody has the keyboard and mouse, and the answer says so ([`super::input::poll`]).
///
/// # Safety
/// `input` is valid for the call, as large as its `size` says, and its keys for their count.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_input_v1(input: *const crate::pages::host::Input) -> u32 {
    // SAFETY: the caller's contract, passed on.
    std::panic::catch_unwind(|| unsafe { super::input::poll(input) }).unwrap_or(0)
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

/// The game's picture of the world is in the back buffer, its HUD and menus not yet: the pages in
/// the world are drawn now, under those. Optional for a runtime; `romevi_present_v1` follows for
/// the same frame, and draws them itself when this was not called.
///
/// # Safety
/// As [`romevi_present_v1`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_present_world_v1(present: *const crate::pages::compose::Present) {
    let _ = std::panic::catch_unwind(|| unsafe { crate::pages::compose::present_world(present) });
}

/// The runtime hands over its table: check the game, fill in the environment, install the frame
/// driver. Hooks can only be installed during this call.
///
/// # Safety
/// `host` points to a valid [`HostV1`] for the duration of the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn romevi_attach_host_v1(host: *const HostV1) -> i32 {
    if host.is_null() {
        return REFUSED;
    }
    // SAFETY: the caller's contract.
    attach_from(unsafe { &*host })
}

/// Whether the framework attached, to ROME VI's own game client or by itself.
pub(crate) fn attached() -> bool {
    ATTACHED.load(Ordering::SeqCst)
}

/// Attach with `host`, the game client's table or the one the framework fills for itself
/// (`crate::selfhost`); once a game run.
pub(crate) fn attach_from(host: &HostV1) -> i32 {
    if ATTACHED.swap(true, Ordering::SeqCst) {
        return REFUSED;
    }
    match std::panic::catch_unwind(|| attach(host)) {
        Ok(Ok(())) => OK,
        Ok(Err(error)) => {
            tracing::error!("ROME VI could not attach: {error}");
            REFUSED
        }
        Err(_) => REFUSED,
    }
}
