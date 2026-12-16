// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The frame driver: once per game frame, right after the game's script scheduler, run the
//! framework's tick. The scheduler runs on whichever of the game's worker threads is free, so
//! two frames' ticks may run on two OS threads (never at once).
//!
//! The runtime replaces the scheduler's call to its post-step at [`SITE`] with [`driver`], which
//! calls the original first, so the game's own scripts always run exactly as before. A tick that
//! panics turns the driver off for the rest of the session; the game carries on without it.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::image::Image;

/// The call in the scheduler, and what it calls.
pub const SITE: u64 = 0x29E_D097;
pub const TARGET: u64 = 0x3DE_C110;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    #[error("the frame driver is already installed")]
    Installed,
    #[error("the runtime refused to replace the scheduler call")]
    Refused,
}

struct Driver {
    original: unsafe extern "C" fn(u32),
    tick: fn(),
}

static DRIVER: OnceLock<Driver> = OnceLock::new();
static STOPPED: AtomicBool = AtomicBool::new(false);

/// Install the driver. Only possible while the runtime is attaching the framework.
pub fn install(image: &Image, tick: fn()) -> Result<(), Error> {
    // SAFETY: TARGET is the scheduler's post-step in the supported build; it takes one u32.
    let original: unsafe extern "C" fn(u32) =
        unsafe { std::mem::transmute(image.at(TARGET) as usize) };
    DRIVER
        .set(Driver { original, tick })
        .map_err(|_| Error::Installed)?;
    // SAFETY: the runtime checks the call at SITE goes to TARGET before patching it.
    let code = unsafe {
        (image.host().replace)(image.at(SITE), image.at(TARGET), driver as *const () as u64)
    };
    if code == 0 {
        Ok(())
    } else {
        Err(Error::Refused)
    }
}

/// Whether a tick panicked and the driver stopped.
pub fn stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

extern "C" fn driver(argument: u32) {
    let Some(driver) = DRIVER.get() else { return };
    // SAFETY: the call the game was making anyway, with its own argument.
    unsafe { (driver.original)(argument) };
    if STOPPED.load(Ordering::Relaxed) {
        return;
    }
    if std::panic::catch_unwind(driver.tick).is_err() {
        STOPPED.store(true, Ordering::Relaxed);
        tracing::error!("the framework's frame tick panicked; it stays off for this session");
    }
}
