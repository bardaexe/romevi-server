// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The frame driver: once per game frame, right after the game's script scheduler, run the
//! framework's tick. The scheduler runs on whichever of the game's worker threads is free, so
//! two frames' ticks may run on two OS threads (never at once).
//!
//! The runtime replaces the scheduler's call to its post-step at [`SITE`] with [`driver`], which
//! calls the original first, so the game's own scripts always run exactly as before. A tick that
//! panics is run again next frame; one that keeps panicking ([`super::tick_failures`]) turns the
//! driver off and calls the handler set by [`on_stop`], which ends the session.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use super::tick_failures::{FAILURE_LIMIT, FAILURE_WINDOW, TickFailures, Verdict};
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
static FAILURES: Mutex<TickFailures> = Mutex::new(TickFailures::new());
static ON_STOP: OnceLock<fn()> = OnceLock::new();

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

/// Set what runs when the tick has panicked too often and the driver stops. Once.
pub fn on_stop(handler: fn()) {
    let _ = ON_STOP.set(handler);
}

/// Whether the tick kept panicking and the driver stopped.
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
        failed(Instant::now());
    }
}

/// The tick panicked at `now`: run it again next frame, or, when it keeps failing, stop and
/// call the stop handler.
fn failed(now: Instant) {
    let verdict = FAILURES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .failed(now);
    match verdict {
        Verdict::Retry { recent } => tracing::error!(
            "the framework's frame tick panicked ({recent} of {FAILURE_LIMIT} allowed within \
             {FAILURE_WINDOW:?}); the next frame runs it again"
        ),
        Verdict::GiveUp => {
            STOPPED.store(true, Ordering::Relaxed);
            tracing::error!(
                "the framework's frame tick panicked {FAILURE_LIMIT} times within \
                 {FAILURE_WINDOW:?}; it stays off and the session ends"
            );
            if let Some(handler) = ON_STOP.get() {
                handler();
            }
        }
    }
}
